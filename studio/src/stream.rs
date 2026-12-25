//! Frame-accurate H.264/AAC encoding and packetization for both recording
//! and RTMP. Accept one NV12 picture per tick and interleave the
//! encoders by media time, independent of their thread/driver latency.
mod software;
use crate::{
    flv::Tag,
    foundation::{
        Packet, Transform,
        encode::{self, Codec, Quality},
    },
};
use std::{
    collections::VecDeque,
    io::{self, Result},
};

pub const AUDIO_CONFIG: [u8; 2] = [0x11, 0x90]; // AAC-LC, 48 kHz stereo
fn error(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}

fn video_units(data: &[u8], prefix: Option<usize>) -> Result<Vec<&[u8]>> {
    use filmcraft_bitstream::{annexb_nals, length_prefixed_nals};
    // Prefer a negotiated length size. An AVC unit of 256..511 bytes
    // otherwise looks exactly like a three-byte Annex B start code.
    let annex = data.starts_with(&[0, 0, 0, 1]) || data.starts_with(&[0, 0, 1]);
    let units = if (prefix.is_some() || !annex || data.starts_with(&[0, 0, 1]))
        && let Ok(units) = length_prefixed_nals(data, prefix.unwrap_or(4))
        && units.iter().all(|n| !n.is_empty() && n[0] & 0x80 == 0)
    {
        units
    } else if annex {
        annexb_nals(data)
    } else {
        return Err(error("Invalid AVC unit length."));
    };
    if units.is_empty() {
        return Err(error("The encoder returned an empty AVC frame."));
    }
    Ok(units)
}

#[derive(Default)]
struct Avc {
    min_level: u8,
    prefix: Option<usize>,
    sps: Vec<u8>,
    pps: Vec<u8>,
    header: Option<Tag>,
}
impl Avc {
    fn configure(&mut self, bytes: &[u8]) {
        use oxideav_h264::avcc::AvcDecoderConfigurationRecord;
        // MF specifies Annex B. Also accept ISO AVC configuration records.
        // In-band SPS/PPS, when present, take precedence over these defaults.
        if let Ok(record) = AvcDecoderConfigurationRecord::parse(bytes) {
            self.prefix = Some(record.length_size as usize);
            self.sps = record.sps.into_iter().next().unwrap_or_default();
            self.pps = record.pps.into_iter().next().unwrap_or_default();
        } else if let Ok(units) = video_units(bytes, None) {
            for nal in units {
                self.parameter(nal);
            }
        }
    }
    fn parameter(&mut self, nal: &[u8]) -> bool {
        match nal[0] & 31 {
            7 => self.sps = nal.to_vec(),
            8 => self.pps = nal.to_vec(),
            _ => return false,
        }
        true
    }
    fn pack(&mut self, bytes: &[u8], ms: u32) -> Result<Option<Tag>> {
        let mut out = Vec::with_capacity(bytes.len() + 16);
        out.extend_from_slice(&[0x27, 1, 0, 0, 0]);
        let mut idr = false;
        let mut picture = false;
        for nal in video_units(bytes, self.prefix)? {
            let kind = nal[0] & 31;
            if self.parameter(nal) || kind == 9 {
                continue;
            }
            idr |= kind == 5;
            picture |= matches!(kind, 1..=5);
            out.extend_from_slice(&(nal.len() as u32).to_be_bytes());
            out.extend_from_slice(nal);
        }
        // A standalone parameter-set sample does not advance the video clock.
        if !picture {
            return Ok(None);
        }
        if self.header.is_none() {
            if self.sps.len() < 4
                || self.sps[0] & 31 != 7
                || self.pps.first().is_none_or(|b| b & 31 != 8)
                || !idr
            {
                return Err(error(
                    "H.264 encoder did not send a complete first keyframe.",
                ));
            }
            // Both the avcC summary and its embedded SPS must advertise
            // the same level. Leave the GPU driver's value untouched.
            self.sps[3] = self.sps[3].max(self.min_level);
            let mut config = vec![
                0x17,
                0,
                0,
                0,
                0,
                1,
                self.sps[1],
                self.sps[2],
                self.sps[3],
                0xff,
                0xe1,
            ];
            for (i, bytes) in [&self.sps, &self.pps].into_iter().enumerate() {
                if i == 1 {
                    config.push(1)
                }
                let len = u16::try_from(bytes.len()).map_err(error)?;
                config.extend_from_slice(&len.to_be_bytes());
                config.extend_from_slice(bytes);
            }
            self.header = Some(Tag {
                video: true,
                ms: 0,
                data: config.into(),
            });
        }
        if idr {
            out[0] = 0x17
        }
        Ok(Some(Tag {
            video: true,
            ms,
            data: out.into(),
        }))
    }
}

enum Video {
    System(Transform),
    Rust(Box<software::Encoder>),
}
pub struct Stream {
    video: Video,
    pixels: usize,
    audio: Option<Transform>,
    fps: u32,
    input: u64,
    audio_input: u64,
    partial: Vec<u8>,
    avc: Avc,
    video_queue: VecDeque<Tag>,
    audio_queue: VecDeque<Tag>,
    frames: u64,
    blocks: u64,
    sent_config: bool,
}
fn timestamp(frame: u64, rate: u32) -> i64 {
    (frame * 10_000_000 / u64::from(rate)) as i64
}

impl Stream {
    pub fn new(codec: Codec, q: Quality, audio_kbps: Option<u32>) -> Result<Self> {
        Self::tuned(codec, q, audio_kbps, encode::Preset::Live)
    }
    pub fn tuned(
        codec: Codec,
        q: Quality,
        audio_kbps: Option<u32>,
        preset: encode::Preset,
    ) -> Result<Self> {
        q.validate().map_err(error)?;
        // Hardware is always negotiated with the selected driver. For live
        // CPU capture prefer the low-latency Windows transform. Software
        // exports and unsupported capture sizes use the Rust encoder.
        let video = if codec == Codec::Cpu && preset != encode::Preset::Live {
            Video::Rust(software::Encoder::new(q, preset))
        } else {
            match encode::h264(codec, q, preset) {
                Ok(t) => Video::System(t),
                Err(_) if codec == Codec::Cpu => Video::Rust(software::Encoder::new(q, preset)),
                Err(e) => return Err(error(e)),
            }
        };
        let audio = audio_kbps.map(encode::aac).transpose().map_err(error)?;
        let min_level = if matches!(video, Video::Rust(_)) {
            software::level(q)
        } else {
            0
        };
        Ok(Self {
            video,
            pixels: q.width as usize * q.height as usize,
            audio,
            fps: q.fps,
            input: 0,
            audio_input: 0,
            partial: Vec::new(),
            avc: Avc {
                min_level,
                ..Default::default()
            },
            video_queue: VecDeque::new(),
            audio_queue: VecDeque::new(),
            frames: 0,
            blocks: 0,
            sent_config: false,
        })
    }
    pub fn frame(&mut self, nv12: &[u8], pcm: &[u8]) -> Result<Vec<Tag>> {
        if nv12.len() != self.pixels * 3 / 2 || !pcm.len().is_multiple_of(4) {
            return Err(error("Incomplete video or stereo audio frame."));
        }
        let time = timestamp(self.input, self.fps);
        let duration = timestamp(self.input + 1, self.fps) - time;
        self.input += 1;
        match &mut self.video {
            Video::System(t) => {
                let packets = t.submit(nv12, time, duration).map_err(error)?;
                self.pictures(packets)?;
            }
            Video::Rust(encoder) => {
                let frame = encoder.encode(nv12);
                self.picture(&frame)?;
            }
        }
        if self.audio.is_some() {
            self.partial.extend_from_slice(pcm);
            while self.partial.len() >= 4096 {
                self.audio_block()?
            }
        }
        self.take(false)
    }
    fn audio_block(&mut self) -> Result<()> {
        let time = timestamp(self.audio_input, 48000);
        self.audio_input += 1024;
        let duration = timestamp(self.audio_input, 48000) - time;
        let frames = self
            .audio
            .as_mut()
            .unwrap()
            .submit(&self.partial[..4096], time, duration)
            .map_err(error)?;
        self.partial.drain(..4096);
        self.sound(frames);
        Ok(())
    }
    fn pictures(&mut self, packets: Vec<Packet>) -> Result<()> {
        if self.frames == 0
            && !packets.is_empty()
            && self.avc.sps.is_empty()
            && let Video::System(t) = &self.video
            && let Some(header) = t.sequence_header()
        {
            self.avc.configure(&header);
        }
        for p in packets {
            self.picture(&p.data)?;
        }
        Ok(())
    }
    fn picture(&mut self, bytes: &[u8]) -> Result<()> {
        let ms = (self.frames * 1000 / u64::from(self.fps)) as u32;
        if let Some(tag) = self.avc.pack(bytes, ms)? {
            self.video_queue.push_back(tag);
            self.frames += 1;
        }
        Ok(())
    }
    fn sound(&mut self, packets: Vec<Packet>) {
        for p in packets {
            let mut data = Vec::with_capacity(p.data.len() + 2);
            data.extend_from_slice(&[0xaf, 1]);
            data.extend_from_slice(&p.data);
            self.audio_queue.push_back(Tag {
                video: false,
                ms: (self.blocks * 1024 * 1000 / 48000) as u32,
                data: data.into(),
            });
            self.blocks += 1;
        }
    }
    fn take(&mut self, flush: bool) -> Result<Vec<Tag>> {
        let mut out = vec![];
        if !self.sent_config
            && let Some(header) = &self.avc.header
        {
            out.push(header.clone());
            if self.audio.is_some() {
                out.push(Tag {
                    video: false,
                    ms: 0,
                    data: [&[0xaf, 0][..], &AUDIO_CONFIG].concat().into(),
                });
            }
            self.sent_config = true;
        }
        loop {
            let (v, a) = (self.video_queue.front(), self.audio_queue.front());
            let video = match (v, a) {
                (Some(v), Some(a)) => v.ms <= a.ms,
                (Some(_), None) if flush || self.audio.is_none() => true,
                (None, Some(_)) if flush => false,
                _ => break,
            };
            out.push(
                if video {
                    self.video_queue.pop_front()
                } else {
                    self.audio_queue.pop_front()
                }
                .unwrap(),
            );
        }
        if self.video_queue.len() > 240 || self.audio_queue.len() > 240 {
            return Err(error("One encoder stopped returning packets."));
        }
        Ok(out)
    }
    pub fn finish(mut self) -> Result<Vec<Tag>> {
        if !self.partial.is_empty() {
            self.partial.resize(4096, 0);
            self.audio_block()?;
        }
        if let Video::System(t) = &mut self.video {
            let packets = t.finish().map_err(error)?;
            self.pictures(packets)?;
        }
        if let Some(a) = &mut self.audio {
            let packets = a.finish().map_err(error)?;
            self.sound(packets);
        }
        if self.frames != self.input || self.blocks != self.audio_input / 1024 {
            return Err(error("An encoder returned an incomplete recording."));
        }
        self.take(true)
    }
}

/// Advertise an adapter only after producing a complete, usable keyframe.
pub fn detect(q: Quality) -> Codec {
    for codec in [Codec::Nvidia, Codec::Intel, Codec::Amd] {
        if let Ok(mut encoder) = Stream::new(codec, q, None) {
            let black = vec![128; q.width as usize * q.height as usize * 3 / 2];
            let check = || -> Result<bool> {
                let mut output = encoder.frame(&black, &[])?;
                output.extend(encoder.frame(&black, &[])?);
                output.extend(encoder.finish()?);
                Ok(output.iter().any(Tag::is_keyframe))
            };
            if check().unwrap_or(false) {
                return codec;
            }
        }
    }
    Codec::Cpu
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cpu_handles_tiny_crops_and_rejects_incomplete_input() {
        use encode::Preset::*;
        assert!(
            Stream::tuned(Codec::Cpu, encode::Quality::new(3, 2, 30, 500), None, Fast).is_err()
        );
        for (w, h) in [(2, 2), (40, 18), (96, 54)] {
            for preset in [Fast, Balanced, Quality, Live] {
                let q = encode::Quality::new(w, h, 30, 500);
                let mut stream = Stream::tuned(Codec::Cpu, q, None, preset).unwrap();
                let mut tags = vec![];
                let mut data = vec![128; (w * h * 3 / 2) as usize];
                assert!(stream.frame(&data[1..], &[]).is_err());
                for i in 0..5 {
                    data[..(w * h) as usize].fill(16 + i * 40);
                    tags.extend(stream.frame(&data, &[]).unwrap());
                }
                tags.extend(stream.finish().unwrap());
                assert_eq!(tags.len(), 6);
                assert!(tags[1].is_keyframe());
                let avc =
                    oxideav_h264::avcc::AvcDecoderConfigurationRecord::parse(&tags[0].data[5..])
                        .unwrap();
                let header = avc.parsed_sps().unwrap();
                assert_eq!(header.cropped_dimensions(), (w, h));
            }
        }
    }
    #[test]
    fn separate_sequence_headers_work_with_both_sample_formats() {
        let annex = [0, 0, 0, 1, 0x67, 100, 0, 40, 0, 0, 1, 0x68, 42];
        let avcc = [
            1, 100, 0, 40, 0xff, 0xe1, 0, 4, 0x67, 100, 0, 40, 1, 0, 2, 0x68, 42,
        ];
        let key = [0, 0, 1, 0x65, 9];
        let mut avc = Avc::default();
        assert!(avc.pack(&key, 0).is_err());
        assert!(avc.pack(&annex, 0).unwrap().is_none());
        assert!(avc.header.is_none());
        assert!(avc.pack(&[0, 0, 1, 0x41, 3], 0).is_err());
        assert!(avc.header.is_none());
        assert_eq!(
            video_units(&[0, 0, 0, 1, 0x65], Some(4)).unwrap(),
            [&[0x65]]
        );
        assert!(avc.pack(&key, 0).unwrap().unwrap().is_keyframe());
        assert_eq!(&avc.header.unwrap().data[5..], avcc);
        for header in [annex.as_slice(), avcc.as_slice()] {
            let mut avc = Avc::default();
            avc.configure(header);
            let mut frame = vec![0; 260];
            frame[..5].copy_from_slice(&[0, 0, 1, 0, 0x65]);
            let packed = avc.pack(&frame, 0).unwrap().unwrap();
            assert!(packed.is_keyframe());
            assert_eq!(&packed.data[5..], frame);
            assert_eq!(&avc.header.unwrap().data[5..], avcc);
        }
        assert!(video_units(&[0, 0, 0, 12, 0x65], None).is_err());
        assert!(video_units(&[0, 0, 1], None).is_err());
    }
    #[test]
    fn packetizes_annex_b_and_sorts_timestamps() {
        let mut stream =
            Stream::new(Codec::Cpu, Quality::new(160, 90, 30, 500), Some(128)).unwrap();
        let mut tags = vec![];
        for _ in 0..75 {
            tags.extend(stream.frame(&[128; 21600], &[0; 6400]).unwrap())
        }
        tags.extend(stream.finish().unwrap());
        assert!(tags[0].data.starts_with(&[0x17, 0, 0, 0, 0, 1]));
        assert_eq!(&tags[1].data[..], &[0xaf, 0, 0x11, 0x90]);
        assert!(tags.windows(2).all(|w| w[0].ms <= w[1].ms));
        assert_eq!(
            tags.iter()
                .filter(|t| t.is_keyframe())
                .map(|t| t.ms)
                .collect::<Vec<_>>(),
            [0, 2000]
        );
        assert_eq!(tags.iter().filter(|t| !t.video).count(), 119);
    }
}
