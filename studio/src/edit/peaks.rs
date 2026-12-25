//! Waveform strips are computed on demand. One worker bounds simultaneous
//! decoders. Keep the original level peaks, never full audio in memory.
use super::sound::Pcm;
use eframe::egui::Context;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
};

type Key = (PathBuf, usize);
pub struct Peaks {
    values: Vec<u8>,
    step_ms: f64,
}
impl Peaks {
    pub fn level(&self, ms: f64, duration: f64) -> f32 {
        if ms + duration <= 0. {
            return 0.;
        }
        let first = (ms / self.step_ms).floor() as usize;
        if first >= self.values.len() {
            return 0.;
        }
        let end = (((ms + duration) / self.step_ms).ceil() as usize)
            .max(first + 1)
            .min(self.values.len());
        f32::from(*self.values[first..end].iter().max().unwrap_or(&0)) / 255.
    }
}

pub(super) fn extract(key: &Key, stop: &AtomicBool) -> Option<Peaks> {
    let mut reader = Pcm::open(&key.0, key.1, 0.).ok()?;
    let mut frames = [[0.; 2]; 960];
    let mut peaks = vec![];
    let mut step = 1usize;
    let mut frame = 0;
    let mut max = 0;
    while !stop.load(Ordering::Relaxed) {
        let n = reader.read(&mut frames).ok()?;
        if n == 0 {
            break;
        }
        let peak = frames[..n]
            .as_flattened()
            .iter()
            .map(|v| v.abs())
            .fold(0f32, f32::max);
        max = max.max((peak * 255.).round() as u8);
        frame += 1;
        if frame == step {
            peaks.push(max);
            max = 0;
            frame = 0;
            if peaks.len() >= 360_000 {
                peaks = peaks
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|v| v[0].max(v[1]))
                    .collect();
                step *= 2;
            }
        }
    }
    if frame > 0 {
        peaks.push(max)
    }
    (!peaks.is_empty()).then_some(Peaks {
        values: peaks,
        step_ms: step as f64 * 20.,
    })
}

pub struct Waves {
    values: HashMap<Key, Option<Peaks>>,
    tx: Option<mpsc::Sender<Key>>,
    rx: mpsc::Receiver<(Key, Option<Peaks>)>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}
impl Waves {
    pub fn new(ctx: &Context) -> Self {
        let (tx, requests) = mpsc::channel();
        let (out, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (cancel, ctx) = (stop.clone(), ctx.clone());
        let worker = thread::spawn(move || {
            while let Ok(key) = requests.recv() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let peaks = extract(&key, &cancel);
                if out.send((key, peaks)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self {
            tx: Some(tx),
            rx,
            stop,
            worker: Some(worker),
            values: HashMap::new(),
        }
    }
    pub fn get(&mut self, path: &Path, stream: usize) -> Option<&Peaks> {
        for (k, v) in self.rx.try_iter() {
            self.values.insert(k, v);
        }
        let key = (path.to_owned(), stream);
        if !self.values.contains_key(&key) {
            if self.values.len() >= 256 {
                return None;
            }
            self.tx.as_ref()?.send(key.clone()).ok()?;
            self.values.insert(key.clone(), None);
        }
        self.values.get(&key)?.as_ref()
    }
}
impl Drop for Waves {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.tx = None;
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}
