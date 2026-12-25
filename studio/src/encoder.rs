use crate::{capture::Pixels, flv::Hub, input};
pub use recordbyme::foundation::encode::{Codec, Quality};
pub use recordbyme::stream::detect;
use std::{
    io,
    sync::{
        Arc, Weak,
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    thread,
    time::{Duration, Instant},
};
// The recording stays self-describing if a user copies only the MP4 and
// some of its WAV files. Slot order is system sound, then microphone.
pub const QUICK_MIXES: [([bool; 2], &str); 3] = [
    ([true, false], "RES Producer (system)"),
    ([false, true], "RES Producer (microphone)"),
    ([true, true], "RES Producer (system + microphone)"),
];

// Keep microphone / desktop separation when opening pre-rebrand recordings.
pub fn quick_sources(label: &[u8]) -> Option<[bool; 2]> {
    let suffix = label
        .strip_prefix(b"RES Producer")
        .or_else(|| label.strip_prefix(b"Record By Me"))?;
    QUICK_MIXES
        .iter()
        .find(|(_, name)| name.as_bytes().strip_prefix(b"RES Producer") == Some(suffix))
        .map(|(pair, _)| *pair)
}

#[test]
fn recognizes_both_generations_of_audio_track_labels() {
    for (sources, name) in QUICK_MIXES {
        for brand in ["RES Producer", "Record By Me"] {
            assert_eq!(
                quick_sources(name.replace("RES Producer", brand).as_bytes()),
                Some(sources)
            );
        }
    }
    assert_eq!(quick_sources(b"Other (system)"), None);
    assert_eq!(quick_sources(b"RES Producer (system) (copy)"), None);
}

struct Packet {
    ms: u64,
    // None repeats the previous NV12 picture, never its audio or timestamp.
    video: Option<Vec<u8>>,
    pcm: Vec<u8>,
}

pub struct Encoder {
    q: Quality,
    frames: SyncSender<Packet>,
    last: Weak<Pixels>,
    recycled: Receiver<Vec<u8>>,
    writer: thread::JoinHandle<io::Result<()>>,
}

enum Target {
    Studio(Hub),
    File(Box<recordbyme::mp4::Writer>),
}
impl Target {
    fn send(&mut self, tags: Vec<crate::flv::Tag>) -> io::Result<()> {
        for tag in tags {
            match self {
                Self::Studio(hub) => hub.push(tag)?,
                Self::File(file) => file.push(&tag)?,
            }
        }
        Ok(())
    }
}

impl Encoder {
    pub fn start(q: Quality, codec: Codec, hub: Hub) -> io::Result<Self> {
        Self::open(q, codec, Target::Studio(hub), true)
    }
    pub fn record(
        q: Quality,
        codec: Codec,
        dest: &tempfile::NamedTempFile,
        sources: [bool; 2],
    ) -> io::Result<Self> {
        let label = QUICK_MIXES
            .iter()
            .find(|(pair, _)| *pair == sources)
            .map(|(_, name)| *name);
        let file = recordbyme::mp4::Writer::live(dest.as_file().try_clone()?, q, label)?;
        Self::open(q, codec, Target::File(Box::new(file)), label.is_some())
    }

    fn open(q: Quality, codec: Codec, mut target: Target, audio: bool) -> io::Result<Self> {
        let bytes = q.width as usize * q.height as usize * 3 / 2;
        let capacity = (q.fps as usize * 3 / 4)
            .min(144_000_000 / bytes.max(1))
            .max(1);
        let (frames, pending) = mpsc::sync_channel::<Packet>(capacity);
        let (recycle, recycled) = mpsc::sync_channel(3);
        let (signal, started) = mpsc::sync_channel(1);
        let writer = thread::spawn(move || {
            // Close every subscriber on both success and failure, including
            // when the selected adapter disappears while opening the stream.
            struct Close(Option<Hub>);
            impl Drop for Close {
                fn drop(&mut self) {
                    if let Some(hub) = &self.0 {
                        hub.close()
                    }
                }
            }
            let _close = Close(match &target {
                Target::Studio(hub) => Some(hub.clone()),
                _ => None,
            });
            let mut stream = match recordbyme::stream::Stream::new(codec, q, audio.then_some(128)) {
                Ok(stream) => stream,
                Err(error) => {
                    let _ = signal.send(Err(io::Error::other(error.to_string())));
                    return Err(error);
                }
            };
            if signal.send(Ok(())).is_err() {
                return Ok(());
            }
            let mut next = 0u64;
            let mut previous = vec![];
            for packet in pending {
                let fps = u64::from(q.fps);
                let start = (packet.ms * fps + 500) / 1000;
                let count = packet.pcm.len() as u64 / 4;
                let ticks = ((count * fps + 24000) / 48000).max(1);
                let end = start + ticks;
                if end <= next || end - next > fps * 3 {
                    return Err(io::Error::other("Invalid recording clock."));
                }
                // During a capture stall, audio spans all elapsed ticks. Hold
                // the previous picture up to the last tick. The new picture
                // belongs to the instant at which capture actually resumed.
                let current = packet.video.as_deref().unwrap_or(&previous);
                if current.is_empty() {
                    return Err(io::Error::other("No initial picture."));
                }
                while next < end {
                    let picture = if next + 1 == end || previous.is_empty() {
                        current
                    } else {
                        &previous
                    };
                    let at = |tick: u64| {
                        ((tick.saturating_sub(start).min(ticks) * count / ticks) as usize) * 4
                    };
                    let pcm = &packet.pcm[at(next)..at(next + 1)];
                    target.send(stream.frame(picture, pcm)?)?;
                    next += 1;
                }
                if let Some(video) = packet.video {
                    let old = std::mem::replace(&mut previous, video);
                    if !old.is_empty() {
                        let _ = recycle.try_send(old);
                    }
                }
            }
            target.send(stream.finish()?)?;
            if let Target::File(file) = target {
                file.finish()?
            }
            Ok(())
        });
        started
            .recv_timeout(Duration::from_secs(8))
            .map_err(|_| io::Error::other("The encoder could not start."))??;
        Ok(Self {
            q,
            frames,
            last: Weak::new(),
            recycled,
            writer,
        })
    }

    pub fn push(&mut self, ms: u64, pixels: &Arc<Pixels>, pcm: Vec<u8>) -> io::Result<()> {
        // Immutable frame identity is cheaper than comparing millions of pixels.
        // A weak reference keeps the address unique without pinning the buffer.
        let identity = Arc::downgrade(pixels);
        let video = if self.last.ptr_eq(&identity) {
            None
        } else {
            if (pixels.width, pixels.height) != (self.q.width, self.q.height) {
                return Err(io::Error::other("Unexpected frame dimensions."));
            }
            let mut video = self.recycled.try_recv().unwrap_or_default();
            input::convert(self.q.width, self.q.height, false, &pixels.bgra, &mut video)?;
            Some(video)
        };
        let mut packet = Packet { ms, video, pcm };
        let start = Instant::now();
        loop {
            match self.frames.try_send(packet) {
                Ok(()) => {
                    self.last = identity;
                    return Ok(());
                }
                Err(TrySendError::Full(back)) if start.elapsed() < Duration::from_secs(2) => {
                    packet = back;
                    thread::sleep(Duration::from_millis(2));
                }
                Err(_) => return Err(io::Error::other("Video encoder stopped accepting frames")),
            }
        }
    }

    pub fn finish(self) -> io::Result<()> {
        drop(self.frames);
        let deadline = Instant::now() + Duration::from_secs(15);
        while !self.writer.is_finished() {
            if Instant::now() >= deadline {
                return Err(io::Error::other("Encoder shutdown timed out."));
            }
            thread::sleep(Duration::from_millis(2));
        }
        self.writer
            .join()
            .map_err(|_| io::Error::other("Encoder stopped unexpectedly"))?
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_picture_stays_in_sync_when_the_final_capture_tick_was_delayed() {
        for fps in [30, 60] {
            let q = Quality::new(160, 90, fps, 450);
            let file = tempfile::Builder::new().suffix(".mp4").tempfile().unwrap();
            let mut encoder = Encoder::record(q, Codec::Cpu, &file, [true, false]).unwrap();
            let pixels = Arc::new(Pixels {
                width: 160,
                height: 90,
                bgra: vec![160; 160 * 90 * 4],
            });
            let regular = vec![0; (input::RATE / fps * 4) as usize];
            for i in 0..fps / 2 {
                encoder
                    .push(u64::from(i * 1000 / fps), &pixels, regular.clone())
                    .unwrap();
            }
            encoder.push(500, &pixels, vec![0; 96000]).unwrap();
            encoder.finish().unwrap();
            let info = crate::edit::media::Info::probe(file.path()).unwrap();
            assert!(
                (info.duration - 1000.).abs() < 65.,
                "{fps} fps video was {} ms",
                info.duration
            );
        }
    }

    #[test]
    fn repeated_pictures_keep_timestamps_and_take_fresh_audio_at_every_tick() {
        let q = Quality::new(160, 90, 30, 450);
        let file = tempfile::Builder::new().suffix(".mp4").tempfile().unwrap();
        let mut encoder = Encoder::record(q, Codec::Cpu, &file, [true, false]).unwrap();
        let picture = |bgra: [u8; 4]| {
            Arc::new(Pixels {
                width: 160,
                height: 90,
                bgra: bgra.repeat(160 * 90),
            })
        };
        let red = picture([0, 0, 255, 255]);
        let mut frame = red;
        let broken = Arc::new(Pixels {
            width: 180,
            height: 80,
            bgra: frame.bgra.clone(),
        });
        assert!(encoder.push(0, &broken, vec![]).is_err());
        for tick in 0..30 {
            let mut pcm = vec![0; 6400];
            if tick == 8 || tick == 24 {
                pcm[..192].fill(33);
            }
            if tick == 15 {
                drop(frame);
                assert!(encoder.last.upgrade().is_none(), "do not pin old pixels");
                frame = picture([255, 0, 0, 255]);
                assert!(!encoder.last.ptr_eq(&Arc::downgrade(&frame)));
            }
            encoder.push(tick * 1000 / 30, &frame, pcm).unwrap();
        }
        encoder.finish().unwrap();
        // Media Foundation cannot share the delete-on-close temp handle.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("repeat.mp4");
        drop(file.persist(&path).unwrap());
        let mut track = crate::foundation::decode::Track::video(&path).unwrap();
        let mut count = 0;
        while track.read().unwrap().is_some() {
            count += 1;
        }
        assert_eq!(count, 30);
        drop(track);
        let info = crate::edit::media::Info::probe(&path).unwrap();
        let mut decoder = crate::edit::media::Decoder::new(&path, [160, 90], &info);
        for (at, idx) in [(350., 0), (880., 2)] {
            let image = decoder.frame(at).unwrap();
            assert!(image[idx] > 200 && image[2 - idx] < 40);
        }
        drop(decoder);
        let samples = crate::rehearsal::samples(&path);
        assert!(samples.len().abs_diff(48000) < 2048);
        for center in [8 * 1600, 24 * 1600] {
            assert!(
                samples[center - 1600..center + 2400]
                    .iter()
                    .any(|v| v[0] > 1000)
            );
        }
    }

    #[test]
    fn encoded_audio_video_and_regular_keyframes() {
        let hub = Hub::default();
        let tags = hub.subscribe(0);
        let q = Quality::new(320, 180, 30, 600);
        let mut encoder = Encoder::start(q, Codec::Cpu, hub).unwrap();
        let frame = Arc::new(Pixels {
            width: 320,
            height: 180,
            bgra: vec![128; 320 * 180 * 4],
        });
        let pcm = vec![0; 6400];
        for index in 0..75 {
            encoder
                .push(index * 1000 / 30, &frame, pcm.clone())
                .unwrap();
        }
        encoder.finish().unwrap();
        let tags: Vec<_> = tags.iter().collect();
        let keys: Vec<_> = tags
            .iter()
            .filter(|t| t.is_keyframe())
            .map(|t| t.ms)
            .collect();
        assert_eq!(keys, [0, 2000]);
        assert_eq!(
            tags.iter().filter(|t| t.video && t.data[1] == 1).count(),
            75
        );
        assert!(tags.iter().filter(|t| !t.video).count() >= 115);
    }
}
