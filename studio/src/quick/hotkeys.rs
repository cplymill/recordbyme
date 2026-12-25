//! Register two specific shortcuts for the duration of an active take.
//! No keyboard hook or background key polling.
use eframe::egui::Context;
use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::Duration,
};
use windows::Win32::UI::{
    Input::KeyboardAndMouse::{
        MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
    },
    WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW, WM_HOTKEY},
};

pub enum Action {
    Stop,
    Pause,
    Unavailable,
}
pub struct Hotkeys {
    pub receiver: Receiver<Action>,
    close: Sender<()>,
    worker: Option<JoinHandle<()>>,
}
impl Hotkeys {
    pub fn listen(ctx: Context) -> Self {
        let (post, receiver) = mpsc::channel();
        let (close, end) = mpsc::channel();
        let worker = thread::spawn(move || {
            let modifiers = MOD_ALT | MOD_CONTROL | MOD_NOREPEAT;
            // SAFETY: thread-specific registrations without an HWND. This
            // worker owns the queue and unregisters only shortcuts it acquired.
            unsafe {
                let mut keys = Vec::new();
                for (id, key) in [(1, 'R'), (2, 'P')] {
                    if RegisterHotKey(None, id, modifiers, key as u32).is_ok() {
                        keys.push(id)
                    }
                }
                if keys.len() != 2 {
                    for id in keys {
                        let _ = UnregisterHotKey(None, id);
                    }
                    let _ = post.send(Action::Unavailable);
                    ctx.request_repaint();
                    return;
                }
                while let Err(RecvTimeoutError::Timeout) =
                    end.recv_timeout(Duration::from_millis(35))
                {
                    let mut message = MSG::default();
                    while PeekMessageW(&mut message, None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE)
                        .as_bool()
                    {
                        let action = match message.wParam.0 {
                            1 => Action::Stop,
                            2 => Action::Pause,
                            _ => continue,
                        };
                        let _ = post.send(action);
                        ctx.request_repaint();
                    }
                }
                for id in keys {
                    let _ = UnregisterHotKey(None, id);
                }
            }
        });
        Self {
            receiver,
            close,
            worker: Some(worker),
        }
    }
}
impl Drop for Hotkeys {
    fn drop(&mut self) {
        let _ = self.close.send(());
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}
