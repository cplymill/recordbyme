//! Keep decoding, rendering and PCM work off the GUI thread. Scrubbing
//! replaces pending requests and retains at most one completed frame.
use super::{Result, mix::Mixer, model::Edit, project::Source, render::Renderer, timeline::Time};
use crate::audio::{Feed, Monitor};
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

struct Request {
    edit: Arc<Edit>,
    time: Time,
    size: [u32; 2],
    generation: u64,
}
pub struct Preview {
    request: Option<mpsc::SyncSender<()>>,
    latest: Arc<Mutex<Option<Request>>>,
    ready: Arc<Mutex<Option<Frame>>>,
    worker: Option<JoinHandle<()>>,
    last: Option<(Time, [u32; 2], u64)>,
    pub texture: Option<TextureHandle>,
    picture: Option<(u64, Arc<ColorImage>)>,
    pub error: Option<String>,
}
struct Frame {
    image: Result<ColorImage>,
    generation: u64,
}

fn render(renderer: &mut Renderer, request: &Request) -> Result<ColorImage> {
    let pix = renderer.frame(&request.edit, request.time)?;
    Ok(ColorImage::from_rgba_premultiplied(
        request.size.map(|n| n as usize),
        pix.data(),
    ))
}
impl Preview {
    pub fn new(ctx: &Context, source: &Source) -> Self {
        let ctx = ctx.clone();
        let source = source.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        let latest = Arc::new(Mutex::new(None::<Request>));
        let ready = Arc::new(Mutex::new(None));
        let (inbox, outbox) = (latest.clone(), ready.clone());
        let worker = thread::spawn(move || {
            let mut renderer = None;
            let mut size = [0, 0];
            while rx.recv().is_ok() {
                let Some(request) = inbox.lock().unwrap().take() else {
                    continue;
                };
                if size != request.size {
                    size = request.size;
                    renderer = Some(Renderer::new(&source, size));
                }
                let image = render(renderer.as_mut().unwrap(), &request);
                *outbox.lock().unwrap() = Some(Frame {
                    image,
                    generation: request.generation,
                });
                ctx.request_repaint();
            }
        });
        Self {
            request: Some(tx),
            latest,
            ready,
            worker: Some(worker),
            last: None,
            texture: None,
            picture: None,
            error: None,
        }
    }
    pub fn thumbnail(&self, revision: u64) -> Option<String> {
        let (generation, picture) = self.picture.as_ref()?;
        if revision != *generation || self.error.is_some() {
            return None;
        }
        super::thumbnails::encode(picture)
    }
    pub fn show(
        &mut self,
        ctx: &Context,
        edit: &Arc<Edit>,
        time: Time,
        size: [u32; 2],
        generation: u64,
    ) {
        if let Some(frame) = self.ready.lock().unwrap().take()
            && frame.generation == generation
        {
            match frame.image {
                Ok(image) => {
                    self.error = None;
                    let image = Arc::new(image);
                    self.picture = Some((generation, image.clone()));
                    if let Some(tex) = &mut self.texture {
                        tex.set(image, TextureOptions::LINEAR)
                    } else {
                        self.texture =
                            Some(ctx.load_texture("Edit preview", image, TextureOptions::LINEAR))
                    }
                }
                Err(error) => self.error = Some(error),
            }
        }
        let key = (time, size, generation);
        if self.last == Some(key) {
            return;
        }
        self.last = Some(key);
        *self.latest.lock().unwrap() = Some(Request {
            edit: edit.clone(),
            time,
            size,
            generation,
        });
        if let Some(sender) = &self.request {
            match sender.try_send(()) {
                Ok(()) | Err(mpsc::TrySendError::Full(())) => {}
                Err(mpsc::TrySendError::Disconnected(_)) => {
                    self.error = Some("The preview stopped. Reopen this project.".into())
                }
            }
        }
    }
    #[cfg(all(feature = "screenshots", not(test)))]
    pub fn prepare(
        &mut self,
        ctx: &Context,
        source: &Source,
        edit: &Arc<Edit>,
        time: Time,
        size: [u32; 2],
    ) {
        let mut renderer = Renderer::new(source, size);
        let image = render(
            &mut renderer,
            &Request {
                edit: edit.clone(),
                time,
                size,
                generation: 0,
            },
        )
        .unwrap();
        self.texture = Some(ctx.load_texture("Sample preview", image, TextureOptions::LINEAR));
    }
}
impl Drop for Preview {
    fn drop(&mut self) {
        self.request = None;
        self.latest.lock().unwrap().take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[derive(Default)]
struct Sound {
    stop: AtomicBool,
    volume: AtomicU32,
    start: Mutex<Option<Instant>>,
    error: Mutex<Option<String>>,
}
impl Sound {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
    fn run(
        &self,
        source: &Source,
        edit: &Edit,
        start: f64,
        reference: Option<crate::audio::Reference>,
    ) -> Result<()> {
        let mut mixer = Mixer::new(source, edit, start)?;
        if !mixer.has_audio() {
            return Ok(());
        }
        let feed = Feed::default();
        if self.stopped() {
            return Ok(());
        }
        let _monitor = Monitor::open(feed.clone(), reference)
            .ok_or("No audio output is available. Playing silently.")?;
        let mut submitted = 0.;
        let mut clock = None;
        while !self.stopped() {
            let Some(mut pcm) = mixer.block()? else { break };
            if self.stopped() {
                return Ok(());
            }
            if feed.lost() {
                return Err("The playback device was disconnected.".into());
            }
            let epoch = *clock.get_or_insert_with(|| {
                let at = Instant::now();
                *self.start.lock().unwrap() = Some(at);
                at
            });
            while submitted - epoch.elapsed().as_secs_f64() * 1000. > 95. {
                if self.stopped() {
                    return Ok(());
                }
                thread::sleep(Duration::from_millis(4));
            }
            let gain = f32::from_bits(self.volume.load(Ordering::Relaxed));
            if gain != 1. {
                for bytes in pcm.as_chunks_mut::<2>().0 {
                    let sample = i16::from_le_bytes([bytes[0], bytes[1]]);
                    bytes.copy_from_slice(&((sample as f32 * gain) as i16).to_le_bytes());
                }
            }
            submitted += pcm.len() as f64 / 192.;
            // If opening a new file missed its deadline, drop only expired
            // samples. Never accumulate a delay that grows through every cut.
            let late = (epoch.elapsed().as_secs_f64() * 1000. - submitted).max(0.);
            if late <= 20. {
                feed.push_clip(&pcm)
            }
        }
        if let Some(epoch) = clock {
            while !self.stopped() && epoch.elapsed().as_secs_f64() * 1000. < submitted + 30. {
                thread::sleep(Duration::from_millis(5));
            }
        }
        Ok(())
    }
}

pub struct Playback {
    origin: f64,
    sound: Arc<Sound>,
    worker: Option<JoinHandle<()>>,
}
impl Playback {
    pub fn start(
        source: &Source,
        edit: &Arc<Edit>,
        origin: f64,
        volume: f32,
        play_audio: bool,
        reference: Option<crate::audio::Reference>,
    ) -> Self {
        let source = source.clone();
        let edit = edit.clone();
        let sound = Arc::new(Sound::default());
        sound.volume.store(volume.to_bits(), Ordering::Relaxed);
        let state = sound.clone();
        let worker = if play_audio {
            Some(thread::spawn(move || {
                if let Err(e) = state.run(&source, &edit, origin, reference) {
                    *state.error.lock().unwrap() = Some(e)
                }
                state.start.lock().unwrap().get_or_insert_with(Instant::now);
            }))
        } else {
            *sound.start.lock().unwrap() = Some(Instant::now());
            None
        };
        Self {
            origin,
            sound,
            worker,
        }
    }
    pub fn position(&self) -> f64 {
        self.origin
            + self
                .sound
                .start
                .lock()
                .unwrap()
                .map_or(0., |a| a.elapsed().as_secs_f64() * 1000.)
    }
    pub fn volume(&self, gain: f32) {
        self.sound
            .volume
            .store(gain.clamp(0., 1.).to_bits(), Ordering::Relaxed)
    }
    pub fn error(&self) -> Option<String> {
        self.sound.error.lock().unwrap().take()
    }
}
impl Drop for Playback {
    fn drop(&mut self) {
        self.sound.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
