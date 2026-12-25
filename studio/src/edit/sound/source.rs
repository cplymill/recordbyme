//! Incremental local demux and decode. Preserve original packet positions
//! until the common 48 kHz conversion so all consumers use the same clock.
use super::{Result, error};
use crate::{
    edit::{
        media::{Info, extension_is},
        probe,
    },
    foundation::{self, decode::Track},
};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};
use symphonia::core::{
    codecs::audio::{
        AudioDecoder,
        well_known::{CODEC_ID_AC3, CODEC_ID_EAC3, CODEC_ID_OPUS},
    },
    formats::{FormatReader, SeekMode, SeekTo},
    units::Timestamp,
};
use windows::Win32::Media::MediaFoundation::*;

#[derive(Default)]
pub(super) struct Chunk {
    pub at: f64,
    pub rate: u32,
    pub channels: usize,
    pub samples: Vec<f32>,
}

enum Decode {
    Symphonia(Box<dyn AudioDecoder>),
    Opus(filmcraft_opus::Decoder),
    Dolby(Box<filmcraft_ac3::Decoder>),
}
pub(super) struct Packets {
    reader: Box<dyn FormatReader>,
    codec: Decode,
    id: u32,
    tick: f64,
    shift: f64,
}
impl Packets {
    fn open(path: &Path, number: usize, shift: f64, start: f64) -> Result<Self> {
        let mut reader = probe::open(path)?;
        let (track, params) = reader
            .tracks()
            .iter()
            .filter_map(|t| Some((t, t.codec_params.as_ref()?.audio()?)))
            .nth(number)
            .ok_or("Audio track not found.")?;
        let id = track.id;
        let tb = track.time_base.ok_or("Missing audio time base.")?;
        let tick = 1000. * tb.numer.get() as f64 / tb.denom.get() as f64;
        // In Ogg the OpusHead pre-skip is in 48 kHz samples. The Ogg
        // reader reports it on the track, outside packet-level trimming.
        // ISO edit lists and Matroska timestamps already give us the offset.
        let shift = shift - probe::opus_delay_ms(path, track);
        let codec = if params.codec == CODEC_ID_OPUS {
            let channels = params.channels.as_ref().map(|c| c.count()).unwrap_or(0);
            Decode::Opus(opus(params.extra_data.as_deref(), channels)?)
        } else if matches!(params.codec, CODEC_ID_AC3 | CODEC_ID_EAC3) {
            Decode::Dolby(Box::default())
        } else {
            Decode::Symphonia(
                symphonia::default::get_codecs()
                    .make_audio_decoder(params, &Default::default())
                    .map_err(error)?,
            )
        };
        // Leave preroll for AAC overlap, Vorbis setup, MP3 reservoirs and
        // packet-based seeks. A seekless container can still be read in order.
        if start - shift > 1000. {
            let ts = Timestamp::new(((start - shift - 500.) / tick).floor() as i64);
            if reader
                .seek(SeekMode::Accurate, SeekTo::Timestamp { ts, track_id: id })
                .is_err()
            {
                reader = probe::open(path)?;
            }
        }
        Ok(Self {
            reader,
            codec,
            id,
            tick,
            shift,
        })
    }

    fn next(&mut self, chunk: &mut Chunk) -> Result<bool> {
        let mut errors = 0;
        while let Some(p) = self.reader.next_packet().map_err(error)? {
            if p.track_id != self.id {
                continue;
            }
            chunk.at = p.pts.get() as f64 * self.tick + self.shift;
            match &mut self.codec {
                Decode::Symphonia(codec) => {
                    let b = match codec.decode(&p) {
                        Ok(b) => b,
                        Err(symphonia::core::errors::Error::DecodeError(_)) if errors < 8 => {
                            errors += 1;
                            continue;
                        }
                        Err(e) => return Err(error(e)),
                    };
                    chunk.rate = b.spec().rate();
                    chunk.channels = b.spec().channels().count();
                    chunk.samples.resize(b.samples_interleaved(), 0.);
                    b.copy_to_slice_interleaved(&mut chunk.samples);
                }
                Decode::Dolby(codec) => dolby(codec, &p.data, chunk)?,
                Decode::Opus(codec) => {
                    let planes = codec.decode(Some(&p.data)).map_err(error)?;
                    let frames = planes.first().ok_or("Missing Opus channel.")?.len();
                    let trim = |n: u64| (n as f64 * self.tick * 48.).round() as usize;
                    let from = trim(p.trim_start.get()).min(frames);
                    let end = frames.saturating_sub(trim(p.trim_end.get())).max(from);
                    chunk.rate = 48000;
                    chunk.channels = codec.channels();
                    chunk.samples.clear();
                    chunk.samples.reserve((end - from) * chunk.channels);
                    for i in from..end {
                        chunk
                            .samples
                            .extend(planes.iter().map(|channel| channel[i]));
                    }
                }
            }
            if !chunk.samples.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

// Ogg and Matroska carry the normal OpusHead. Symphonia prefixes the
// big-endian MP4 dOps payload with the same signature and keeps version 0.
// The container clock already accounts for pre-skip. Apply gain only once.
fn opus(header: Option<&[u8]>, channels: usize) -> Result<filmcraft_opus::Decoder> {
    use filmcraft_opus::{Decoder, OpusHead};
    let mut head = match header {
        Some(h) if h.starts_with(b"OpusHead\0") => OpusHead::from_dops(&h[8..]),
        Some(h) => OpusHead::parse(h),
        None => OpusHead::simple(channels),
    }
    .map_err(error)?;
    if head.channels > 64 || head.streams > 64 {
        return Err("Too many Opus channels.".into());
    }
    // RFC 7845 mapping family 1 uses Vorbis speaker order. Request WAV
    // order from the decoder so the stereo mixer always sees L R C LFE ...
    if head.mapping_family == 1 {
        let order: &[usize] = match head.channels {
            3 => &[0, 2, 1],
            5 => &[0, 2, 1, 3, 4],
            6 => &[0, 2, 1, 5, 3, 4],
            7 => &[0, 2, 1, 6, 5, 3, 4],
            8 => &[0, 2, 1, 7, 5, 6, 3, 4],
            _ => &[],
        };
        if !order.is_empty() {
            head.mapping = order.iter().map(|&i| head.mapping[i]).collect();
        }
    }
    Decoder::from_head(head, 48000).map_err(error)
}

pub(super) enum Source {
    File(Packets),
    System {
        track: Track,
        decoder: Option<Box<filmcraft_ac3::Decoder>>,
        zero: f64,
        first: Option<Chunk>,
    },
    Wave {
        file: File,
        bits: u16,
        frame: u64,
        frames: u64,
    },
}

impl Source {
    pub(super) fn open(path: &Path, number: usize, start: f64) -> Result<Self> {
        if number == 0
            && extension_is(path, &["wav"])
            && let Some(input) = Self::wave(path, start)
        {
            return Ok(input);
        }
        let offset = if extension_is(path, &["mp4", "m4a", "m4v", "mov"]) {
            Info::probe(path)?
                .audio_offsets_ms
                .get(number)
                .copied()
                .unwrap_or(0.)
        } else {
            0.
        };
        if !extension_is(path, &["wmv", "wma", "avi", "ts", "mts"])
            && let Ok(reader) = Packets::open(path, number, offset, start)
        {
            return Ok(Self::File(reader));
        }
        Self::system(path, number, start, offset)
    }

    pub(super) fn system(path: &Path, number: usize, start: f64, offset: f64) -> Result<Self> {
        let mut track = Track::compressed_audio(path, number)
            .map_err(|e| format!("Cannot open audio track {}. {e}", number + 1))?;
        let kind = unsafe { track.format.GetGUID(&MF_MT_SUBTYPE) }.map_err(error)?;
        let mut decoder = if kind == MFAudioFormat_Dolby_AC3 || kind == MFAudioFormat_Dolby_DDPlus {
            Some(Box::<filmcraft_ac3::Decoder>::default())
        } else {
            track = track.decode_audio().map_err(error)?;
            None
        };
        let mut first = Chunk::default();
        let present = match system_next(&mut track, decoder.as_deref_mut(), &mut first) {
            Err(_) if decoder.is_some() => {
                decoder = None;
                track = Track::audio(path, number).map_err(error)?;
                system_next(&mut track, None, &mut first)?
            }
            result => result?,
        };
        if !present {
            return Err("Empty audio track.".into());
        }
        let zero = if extension_is(path, &["ts", "mts"]) {
            Track::transport_origin_ms(path).unwrap_or(first.at)
        } else if extension_is(path, &["wmv", "wma", "avi", "mkv", "webm"]) {
            // ASF timestamps already include codec preroll and track delay.
            0.
        } else {
            first.at - offset
        };
        first.at -= zero;
        let first = if start > first.at + 1000. && track.seek(start + zero - 500.).is_ok() {
            if let Some(d) = &mut decoder {
                d.reset()
            }
            None
        } else {
            Some(first)
        };
        Ok(Self::System {
            track,
            decoder,
            zero,
            first,
        })
    }

    // The app writes the same fixed header for its stereo WAV and long RF64
    // takes, including the temporary files used when joining clips.
    fn wave(path: &Path, start: f64) -> Option<Self> {
        let mut file = File::open(path).ok()?;
        let mut h = [0; 80];
        file.read_exact(&mut h).ok()?;
        if &h[8..12] != b"WAVE"
            || h[16..20] != 28u32.to_le_bytes()
            || &h[48..52] != b"fmt "
            || h[52..56] != 16u32.to_le_bytes()
            || h[56..60] != [1, 0, 2, 0]
            || u32::from_le_bytes(h[60..64].try_into().ok()?) != 48000
            || &h[72..76] != b"data"
        {
            return None;
        }
        let bytes = match &h[..4] {
            b"RF64" if &h[12..16] == b"ds64" => u64::from_le_bytes(h[28..36].try_into().ok()?),
            b"RIFF" if &h[12..16] == b"JUNK" => {
                u32::from_le_bytes(h[76..80].try_into().ok()?) as u64
            }
            _ => return None,
        };
        let bits = u16::from_le_bytes([h[70], h[71]]);
        if !matches!(bits, 16 | 24) || bytes > file.metadata().ok()?.len().checked_sub(80)? {
            return None;
        }
        let step = u64::from(bits / 4);
        if !bytes.is_multiple_of(step) || h[68..70] != (bits / 4).to_le_bytes() {
            return None;
        }
        let frames = bytes / step;
        let frame = ((start * 48.).round() as u64).min(frames);
        file.seek(SeekFrom::Start(80 + frame * step)).ok()?;
        Some(Self::Wave {
            file,
            bits,
            frame,
            frames,
        })
    }

    pub(super) fn next(&mut self, chunk: &mut Chunk) -> Result<bool> {
        match self {
            Self::File(reader) => reader.next(chunk),
            Self::System {
                track,
                decoder,
                zero,
                first,
            } => {
                if let Some(data) = first.take() {
                    *chunk = data;
                    return Ok(true);
                }
                if !system_next(track, decoder.as_deref_mut(), chunk)? {
                    return Ok(false);
                }
                chunk.at -= *zero;
                Ok(true)
            }
            Self::Wave {
                file,
                bits,
                frame,
                frames,
            } => {
                let count = (*frames - *frame).min(2048);
                if count == 0 {
                    return Ok(false);
                }
                let mut data = [0; 2048 * 6];
                let bytes = &mut data[..(count * u64::from(*bits / 4)) as usize];
                file.read_exact(bytes).map_err(error)?;
                chunk.at = *frame as f64 / 48.;
                chunk.rate = 48000;
                chunk.channels = 2;
                pcm(&mut chunk.samples, bytes, *bits as u32, false)?;
                *frame += count;
                Ok(true)
            }
        }
    }
}

fn system_next(
    reader: &mut Track,
    mut decoder: Option<&mut filmcraft_ac3::Decoder>,
    chunk: &mut Chunk,
) -> Result<bool> {
    while let Some((pts, sample)) = reader.read().map_err(error)? {
        let data = foundation::bytes(&sample).map_err(error)?;
        if data.is_empty() {
            continue;
        }
        let ty = &reader.format;
        chunk.at = pts as f64 / 10_000.;
        if let Some(d) = decoder.as_deref_mut() {
            dolby(d, &data, chunk)?;
            if chunk.samples.is_empty() {
                continue;
            }
            return Ok(true);
        }
        // SAFETY: read scalar attributes from the negotiated PCM format of
        // this sample. The slice is owned, with no outstanding decoder lock.
        unsafe {
            chunk.rate = ty
                .GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)
                .map_err(error)?;
            chunk.channels = ty.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).map_err(error)? as usize;
            let bits = ty.GetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE).map_err(error)?;
            let float = ty.GetGUID(&MF_MT_SUBTYPE).map_err(error)? == MFAudioFormat_Float;
            pcm(&mut chunk.samples, &data, bits, float)?;
        }
        return Ok(true);
    }
    Ok(false)
}

// Audio packets may hold several syncframes. Keep the decoder across
// packet boundaries for overlap, and mix only the primary program.
fn dolby(d: &mut filmcraft_ac3::Decoder, mut data: &[u8], c: &mut Chunk) -> Result<()> {
    c.samples.clear();
    while !data.is_empty() {
        let frame = d.decode(data).map_err(error)?;
        let h = frame.header;
        if h.frame_bytes == 0 || h.frame_bytes > data.len() {
            return Err("Truncated AC-3 frame.".into());
        }
        data = &data[h.frame_bytes..];
        if !h.is_primary() {
            continue;
        }
        if !c.samples.is_empty() && (h.sample_rate != c.rate || frame.channels.len() != c.channels)
        {
            return Err("Format changed within an AC-3 packet.".into());
        }
        c.channels = frame.channels.len();
        c.rate = h.sample_rate;
        if c.channels != h.channels() || frame.channels.iter().any(|p| p.len() != h.samples()) {
            return Err("Incomplete AC-3 channels.".into());
        }
        c.samples.reserve(h.samples() * c.channels);
        for i in 0..h.samples() {
            c.samples.extend(frame.channels.iter().map(|p| p[i]));
        }
    }
    Ok(())
}

#[test]
fn dolby_camera_and_surround_use_rust_without_system_decoder() {
    for file in ["camera-audio.mts", "surround.mkv"] {
        let path = crate::rehearsal::fixture(file);
        for start in [0., 1100.] {
            let mut pcm = super::Pcm::open(&path, 0, start).unwrap();
            assert!(
                matches!(
                    &pcm.source,
                    Source::System {
                        decoder: Some(_),
                        ..
                    } | Source::File(Packets {
                        codec: Decode::Dolby(_),
                        ..
                    })
                ),
                "{file} using OS decoder"
            );
            let mut out = vec![[0.; 2]; 24000];
            let n = pcm.read(&mut out).unwrap();
            assert_eq!(n, 24000);
            let i = out
                .iter()
                .position(|p| p[0].abs() > 0.07 && p[1].abs() > 0.07)
                .unwrap();
            let marker = if start == 0. { 8600 } else { 59000 - 1100 * 48 };
            assert!(
                i.abs_diff(marker) < 384,
                "{file} at {start} marker {i} expected {marker}"
            );
        }
    }
}

fn pcm(out: &mut Vec<f32>, data: &[u8], bits: u32, float: bool) -> Result<()> {
    out.clear();
    match (bits, float) {
        (16, false) => out.extend(
            data.as_chunks::<2>()
                .0
                .iter()
                .map(|&s| i16::from_le_bytes(s) as f32 / 32768.),
        ),
        (24, false) => out.extend(
            data.as_chunks::<3>()
                .0
                .iter()
                .map(|&[a, b, c]| i32::from_le_bytes([0, a, b, c]) as f32 / 2147483648.),
        ),
        (32, false) => out.extend(
            data.as_chunks::<4>()
                .0
                .iter()
                .map(|&s| i32::from_le_bytes(s) as f32 / 2147483648.),
        ),
        (32, true) => out.extend(
            data.as_chunks::<4>()
                .0
                .iter()
                .map(|&s| f32::from_le_bytes(s)),
        ),
        (8, false) => out.extend(data.iter().map(|&s| (f32::from(s) - 128.) / 128.)),
        _ => return Err("Unsupported audio sample format.".into()),
    }
    if out.len() * bits as usize / 8 != data.len() {
        return Err("Truncated audio sample.".into());
    }
    Ok(())
}
