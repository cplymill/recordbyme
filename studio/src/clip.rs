//! Local media scenes. A single bounded queue pairs each picture with exactly
//! 1,600 stereo frames. Only the Studio media clock advances the queue.
use crate::{
    audio,
    capture::Pixels,
    edit::{media, sound::Pcm},
    encoder::Quality,
    scene::Scene,
};
use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

const SAMPLES: usize = 1600;
const PCM_BYTES: usize = SAMPLES * 4;
const BUFFER_FRAMES: usize = 6;
const BAD_CLIP: &str = "Could not play this clip. Choose a local MP4, MOV, MKV, WebM, PNG or JPEG.";
const STALL: Duration = Duration::from_secs(8);

#[derive(Clone)]
struct Packet {
    image: Arc<Pixels>,
    sound: Vec<u8>,
}

struct Playback {
    queue: Receiver<Packet>,
    current: Option<Packet>,
    picture: Option<Arc<Pixels>>,
    offset: usize,
    last: Instant,
    preview: Instant,
    has_audio: bool,
    failed: bool,
    // Only a one-shot clip has an end. Count the samples actually played,
    // including silent video frames, and exclude decoder stalls.
    remaining: Option<u64>,
}

#[derive(Clone)]
pub struct Clip {
    pub scene: Scene,
    pub still: bool,
    pub monitor: audio::Feed,
    player: Arc<Mutex<Playback>>,
}

pub fn is_image(path: &Path) -> bool {
    media::extension_is(path, &["jpg", "jpeg", "png"])
}

impl Clip {
    pub fn open(file: &Path, scene: Scene, quality: Quality) -> Result<Self, &'static str> {
        let file =
            media::local_path(&file.to_string_lossy(), Path::new("")).map_err(|_| BAD_CLIP)?;
        let still = is_image(&file);
        if !file.is_file()
            || (!still && !media::extension_is(&file, &["mp4", "m4v", "mov", "mkv", "webm"]))
            || !(1..=4096 * 2304).contains(&(quality.width as u64 * quality.height as u64))
        {
            return Err(BAD_CLIP);
        }
        let (tx, queue) = mpsc::sync_channel(BUFFER_FRAMES);
        let now = Instant::now();
        let player = Arc::new(Mutex::new(Playback {
            queue,
            current: None,
            picture: None,
            offset: 0,
            last: now,
            preview: now,
            has_audio: false,
            failed: false,
            remaining: None,
        }));
        let owner = Arc::downgrade(&player);
        thread::Builder::new()
            .name("scene playback".into())
            .spawn(move || {
                // The owning playback queue never waits for this worker. Dropping
                // the last clip disconnects the bounded channel, including when a
                // worker is waiting for space just before a scene change.
                let play = || -> Result<(), String> {
                    if still {
                        let picture = crate::edit::decode_image(&file.to_string_lossy())?;
                        let image =
                            picture_bgra(picture.width(), picture.height(), picture.data())?;
                        let _ = tx.send(Packet {
                            image,
                            sound: vec![],
                        });
                        return Ok(());
                    }
                    let mut info = media::Info::probe(&file)?;
                    if info.width == 0 || info.height == 0 {
                        return Err(BAD_CLIP.into());
                    }
                    let (w, h) =
                        crate::scene::fit(info.width, info.height, quality.width, quality.height);
                    info.fps = 30.;
                    let count = (info.duration * 30. / 1000.).round().max(1.) as u64;
                    if scene == Scene::Ending
                        && let Some(p) = owner.upgrade()
                    {
                        p.lock().unwrap().remaining = Some(count.saturating_mul(SAMPLES as u64));
                    }
                    let mut video = media::Decoder::new(&file, [w, h], &info);
                    let mut short = vec![];
                    while owner.strong_count() > 0 {
                        let mut audio = (info.audio_count > 0)
                            .then(|| Pcm::open(&file, 0, 0.))
                            .transpose()?;
                        for i in 0..count {
                            let picture = video.frame(i as f64 * 1000. / 30.)?;
                            let image = picture_bgra(w, h, picture)?;
                            let packet = Packet {
                                image,
                                sound: soundtrack(audio.as_mut())?,
                            };
                            if scene != Scene::Ending && count <= BUFFER_FRAMES as u64 {
                                short.push(packet.clone());
                            }
                            if tx.send(packet).is_err() {
                                return Ok(());
                            }
                        }
                        if scene == Scene::Ending {
                            return Ok(());
                        }
                        if !short.is_empty() {
                            // Avoid reopening the same short soundtrack every tick.
                            for packet in short.iter().cycle() {
                                if tx.send(packet.clone()).is_err() {
                                    break;
                                }
                            }
                            return Ok(());
                        }
                    }
                    Ok(())
                };
                if let Err(_error) = play() {
                    #[cfg(test)]
                    eprintln!("Scene playback stopped. {_error}");
                }
            })
            .map_err(|_| BAD_CLIP)?;
        Ok(Self {
            scene,
            still,
            monitor: Default::default(),
            player,
        })
    }

    pub fn picture(&self) -> Option<Arc<Pixels>> {
        self.player.lock().unwrap().picture.clone()
    }
    pub fn has_audio(&self) -> bool {
        self.player.lock().unwrap().has_audio
    }
    pub fn remaining(&self) -> Option<u64> {
        self.player.lock().unwrap().remaining
    }
    pub fn failed(&self) -> bool {
        self.player.lock().unwrap().failed
    }
    pub fn preview(&self, gain: f32) {
        let count = {
            let mut p = self.player.lock().unwrap();
            let frames = (p.preview.elapsed().as_secs_f64() * 30.) as u32;
            if frames == 0 {
                return;
            }
            p.preview += Duration::from_secs_f64(f64::from(frames) / 30.);
            frames.min(4) as usize * SAMPLES
        };
        self.advance(count, gain);
    }

    // The encoder calls this once per output tick, including for 60 fps.
    // On underflow, hold the picture and send silence. Never use a device.
    pub fn advance(&self, count: usize, gain: f32) -> Vec<u8> {
        let mut sound = vec![0; count * 4];
        let mut p = self.player.lock().unwrap();
        if p.failed {
            return sound;
        }
        if self.still && p.picture.is_some() {
            return sound;
        }
        let mut written = 0;
        while written < sound.len() && p.remaining != Some(0) {
            if p.current.is_none() {
                match p.queue.try_recv() {
                    Ok(next) => {
                        p.last = Instant::now();
                        p.has_audio |= !next.sound.is_empty();
                        p.current = Some(next);
                        p.offset = 0;
                    }
                    Err(TryRecvError::Empty) if p.last.elapsed() < STALL => break,
                    Err(_) => {
                        p.failed = true;
                        p.picture = None;
                        break;
                    }
                }
            }
            // The encoder holds the previous picture across dropped ticks.
            // A one-shot video must reach its last frame even on a late tick.
            if written == 0 || self.scene == Scene::Ending {
                p.picture = p.current.as_ref().map(|frame| frame.image.clone());
            }
            if self.still {
                break;
            }
            let n = (PCM_BYTES - p.offset).min(sound.len() - written);
            if let Some(frame) = &p.current
                && frame.sound.len() == PCM_BYTES
                && gain > 0.
            {
                let samples = &frame.sound[p.offset..p.offset + n];
                let output = &mut sound[written..written + n];
                if gain == 1. {
                    output.copy_from_slice(samples);
                } else {
                    for (dst, src) in output
                        .as_chunks_mut::<2>()
                        .0
                        .iter_mut()
                        .zip(samples.as_chunks::<2>().0)
                    {
                        let sample = i16::from_le_bytes(*src) as f32 * gain;
                        dst.copy_from_slice(&(sample.round() as i16).to_le_bytes());
                    }
                }
            }
            if let Some(left) = &mut p.remaining {
                *left = left.saturating_sub((n / 4) as u64);
            }
            written += n;
            p.offset += n;
            if p.offset == PCM_BYTES {
                p.current = None;
            }
        }
        if p.has_audio {
            self.monitor.push_clip(&sound);
        }
        sound
    }
}

fn picture_bgra(width: u32, height: u32, rgba: &[u8]) -> Result<Arc<Pixels>, String> {
    if crate::foundation::pixels::pixel_bytes([width, height])? != rgba.len() {
        return Err("Incomplete clip picture.".into());
    }
    let mut bgra = rgba.to_vec();
    for p in bgra.as_chunks_mut::<4>().0 {
        p.swap(0, 2)
    }
    Ok(Arc::new(Pixels {
        width,
        height,
        bgra,
    }))
}

// The last picture ends each pass even when the audio runs long. Short
// tracks become silence, never microphone or desktop sound.
fn soundtrack(audio: Option<&mut Pcm>) -> Result<Vec<u8>, String> {
    let Some(audio) = audio else {
        return Ok(Vec::new());
    };
    let mut stereo = [[0.; 2]; SAMPLES];
    let n = audio.read(&mut stereo)?;
    let mut bytes = vec![0; PCM_BYTES];
    for (d, &v) in bytes
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .zip(stereo[..n].as_flattened())
    {
        *d = ((v * 32768.).round() as i16).to_le_bytes();
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Engine;
    use std::fs;

    #[test]
    fn short_soundtracks_are_padded_and_long_soundtracks_end_with_the_picture() {
        let dir = tempfile::tempdir().unwrap();
        for n in [3, SAMPLES, SAMPLES + 3, 120 * SAMPLES] {
            let mut writer = crate::wave::Writer::new(dir.path()).unwrap();
            writer.append(&vec![19; n * 4]).unwrap();
            let wav = writer.finish().unwrap();
            let mut track = Pcm::open(wav.path(), 0, 0.).unwrap();
            for i in 0..2 {
                let active = n.saturating_sub(i * SAMPLES).min(SAMPLES) * 4;
                let sound = soundtrack(Some(&mut track)).unwrap();
                assert_eq!(sound.len(), PCM_BYTES);
                assert!(sound[..active].iter().all(|&v| v == 19));
                assert!(sound[active..].iter().all(|&v| v == 0));
            }
        }
        assert!(soundtrack(None).unwrap().is_empty());
    }

    #[test]
    fn rejects_stream_urls_playlists_and_malformed_decoder_output() {
        for path in [
            r"\\server\share\card.mp4",
            "https://example.invalid/open.mp4",
            "intro.mp4",
            r"C:\local.m3u8",
            r"C:\local.mp4:clip.mp4",
        ] {
            assert!(Clip::open(Path::new(path), Scene::Break, Quality::PRESETS[0]).is_err())
        }
        assert!(picture_bgra(1, 1, &[0; 3]).is_err());
        assert!(picture_bgra(u32::MAX, u32::MAX, &[]).is_err());
        let image = picture_bgra(1, 1, &[1, 2, 3, 255]).unwrap();
        assert_eq!(image.bgra, [3, 2, 1, 255]);
    }

    fn wait_until(engine: &mut Engine, ready: impl Fn(&Engine) -> bool) {
        let start = Instant::now();
        while !ready(engine) {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "Timed out, {:?}",
                engine.notice
            );
            thread::sleep(Duration::from_millis(10));
            engine.sync();
        }
    }

    #[test]
    fn video_duration_controls_every_loop_including_short_audio_and_negative_start_times() {
        for name in [
            "silent.mp4",
            "short.mp4",
            "priming.mkv",
            "trailing-audio.webm",
            "offset.webm",
            "original.mov",
        ] {
            let file = crate::rehearsal::fixture(name);
            let audio = name != "silent.mp4";
            let period =
                (media::Info::probe(&file).unwrap().duration * 30. / 1000.).round() as usize;
            assert!((30..=31).contains(&period));
            let clip = Clip::open(&file, Scene::Break, Quality::new(160, 90, 30, 500)).unwrap();
            let start = Instant::now();
            let mut audible = vec![];
            while audible.len() < 85 {
                assert!(start.elapsed() < Duration::from_secs(8), "{name}");
                let next = clip.player.lock().unwrap().queue.try_recv();
                match next {
                    Ok(frame) => {
                        assert_eq!(frame.sound.len(), if audio { PCM_BYTES } else { 0 });
                        audible.push(
                            frame
                                .sound
                                .as_chunks::<2>()
                                .0
                                .iter()
                                .any(|s| i16::from_le_bytes(*s).unsigned_abs() > 500),
                        );
                    }
                    Err(TryRecvError::Empty) => thread::sleep(Duration::from_millis(2)),
                    Err(TryRecvError::Disconnected) => {
                        panic!("{name} stopped after {} frames", audible.len())
                    }
                }
            }
            for pass in 0..3 {
                let at = pass * period;
                assert_eq!(
                    audible[at + 4..at + 9].contains(&true),
                    audio,
                    "{name} pass {pass}"
                );
                assert!(
                    audible[at + 18..at + 22].iter().all(|v| !*v),
                    "{name} replayed its sound too early"
                );
            }
        }
    }

    #[test]
    fn looped_video_keeps_its_audio_through_recording_then_mutes_and_switches_to_a_still() {
        let dir = std::env::temp_dir().join(format!("studio-clip-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let video = dir.join("short intro.mp4");
        let still = dir.join("red card.png");
        image::RgbImage::from_pixel(160, 90, image::Rgb([240, 12, 16]))
            .save(&still)
            .unwrap();
        let mut e = Engine::new(dir.clone());
        e.quality = Quality::new(320, 180, 60, 900);
        crate::rehearsal::sample_clip(&video);
        let cards = Arc::make_mut(&mut e.program.cards);
        cards.starting.file = Some(video.clone());
        cards.away.file = Some(still.clone());
        e.switch(Scene::Starting);
        wait_until(&mut e, Engine::can_start);
        assert_eq!(e.program.card_sound(), "Clip audio only", "{:?}", e.notice);
        // Deliberately hot synthetic mic and loopback inputs must stay out.
        for channel in &mut e.program.channels {
            channel.source = Some(audio::Feed::default());
        }
        e.start_recording();
        wait_until(&mut e, |e| {
            e.recording().is_some_and(|t| t.started.is_some())
        });
        let play = Instant::now();
        let loud = [255, 127, 255, 127].repeat(1600);
        wait_until(&mut e, |e| {
            for ch in &e.program.channels {
                ch.source.as_ref().unwrap().push_clip(&loud);
            }
            play.elapsed() > Duration::from_millis(1950)
        });
        assert!(e.notice.is_none(), "{:?}", e.notice);
        assert!(e.program.active_clip().unwrap().monitor.level() > 0.);
        Arc::make_mut(&mut e.program.cards).starting.muted = true;
        e.sync();
        assert_eq!(e.program.card_sound(), "Clip muted");
        let mute = Instant::now();
        wait_until(&mut e, |_| mute.elapsed() > Duration::from_millis(480));
        assert_eq!(e.program.active_clip().unwrap().monitor.level(), 0.);
        e.switch(Scene::Break);
        wait_until(&mut e, Engine::can_start);
        let card = Instant::now();
        wait_until(&mut e, |_| card.elapsed() > Duration::from_millis(480));
        assert!(
            e.program.active_clip().is_some_and(|clip| clip.still),
            "{:?}",
            e.notice
        );
        assert_eq!(e.program.card_sound(), "All audio muted");
        e.stop_all();
        wait_until(&mut e, |e| !e.active());
        assert!(e.notice.is_none(), "{:?}", e.notice);
        let file = e.last.as_ref().unwrap();
        let sound = crate::rehearsal::samples(file);
        let frames = sound.len();
        let peak = |a: usize, b: usize| {
            sound[a..b]
                .as_flattened()
                .iter()
                .map(|v| v.unsigned_abs())
                .max()
                .unwrap()
        };
        assert!(frames > 48000 * 2);
        for block in 2..18 {
            let level = peak(block * 4800, (block + 1) * 4800);
            assert!((900..5500).contains(&level), "block {block} level {level}");
        }
        assert!(peak(frames - 36000, frames) < 12);
        let info = media::Info::probe(file).unwrap();
        assert!(info.duration > 2400.);
        let mut decoder = media::Decoder::new(file, [16, 9], &info);
        let early = decoder.frame(300.).unwrap().to_vec();
        assert_ne!(early, decoder.frame(500.).unwrap());
        assert!(
            decoder
                .frame(info.duration - 60.)
                .unwrap()
                .as_chunks::<4>()
                .0
                .iter()
                .all(|&[r, g, b, _]| r > 205 && g < 46 && b < 46)
        );
        drop(decoder);
        fs::remove_file(file).unwrap();
        e.safe_break();
        assert!(e.program.active_clip().is_none());
        assert_eq!(e.program.card_sound(), "All audio muted");
        fs::remove_file(video).unwrap();
        fs::remove_file(still).unwrap();
        e.switch(Scene::Starting);
        assert!(e.notice.is_some() && e.program.active_clip().is_none());
        fs::remove_dir(dir).unwrap();
    }
}
