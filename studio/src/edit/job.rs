//! Background work with cooperative cancellation and UI progress.
use super::Result;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

#[derive(Clone, Default)]
pub struct Progress {
    status: Arc<Mutex<(String, f32)>>,
    cancelled: Arc<AtomicBool>,
}
impl Progress {
    pub fn status(&self) -> (String, f32) {
        self.status.lock().unwrap().clone()
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed)
    }
    pub fn check(&self) -> Result<()> {
        if self.cancelled.load(Ordering::Relaxed) {
            Err("Cancelled.".into())
        } else {
            Ok(())
        }
    }
    pub fn update(&self, message: &str, fraction: f32) -> Result<()> {
        self.check()?;
        let mut status = self.status.lock().unwrap();
        status.0.clear();
        status.0.push_str(message);
        status.1 = fraction.clamp(0., 1.);
        Ok(())
    }
}
pub struct Job<T> {
    pub progress: Progress,
    handle: Option<JoinHandle<Result<T>>>,
    join_on_drop: bool,
}
impl<T: Send + 'static> Job<T> {
    pub fn start(label: &str, run: impl FnOnce(&Progress) -> Result<T> + Send + 'static) -> Self {
        let progress = Progress::default();
        let _ = progress.update(label, 0.);
        let state = progress.clone();
        let handle = Some(thread::spawn(move || run(&state)));
        Self {
            progress,
            handle,
            join_on_drop: true,
        }
    }
    /// Only for read-only operations without files to clean up or child
    /// processes to reap. A slow network cannot hold up application exit.
    pub fn read_only(mut self) -> Self {
        self.join_on_drop = false;
        self
    }
    pub fn poll(&mut self) -> Option<Result<T>> {
        if !self.handle.as_ref()?.is_finished() {
            return None;
        }
        Some(
            self.handle
                .take()?
                .join()
                .unwrap_or_else(|_| Err("The operation stopped unexpectedly.".into())),
        )
    }
}
impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.progress.cancel();
        if self.join_on_drop
            && let Some(handle) = self.handle.take()
        {
            let _ = handle.join();
        }
    }
}
