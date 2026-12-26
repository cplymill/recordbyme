//! Studio, Quick Record and the editor are separate processes. A busy
//! window holds a session-local event open. The last handle disappearing
//! ends the quiet period, even when a process exits unexpectedly.
use windows::{
    Win32::{
        Foundation::HANDLE,
        System::Threading::{CreateEventW, OpenEventW, SYNCHRONIZATION_SYNCHRONIZE},
    },
    core::{Owned, PCWSTR, w},
};

const BUSY: PCWSTR = w!("Local\\RESProducer.MediaBusy");

#[derive(Default)]
pub(super) struct Activity {
    marker: Option<Owned<HANDLE>>,
    pub(super) quiet: bool,
}

fn hold(name: PCWSTR) -> Option<Owned<HANDLE>> {
    // SAFETY: callers pass a live, nul-terminated name. Each successful
    // call returns a distinct handle which Owned closes exactly once.
    unsafe {
        CreateEventW(None, true, true, name)
            .ok()
            .map(|h| Owned::new(h))
    }
}

fn busy(name: PCWSTR) -> bool {
    // SAFETY: the name lives through the call. This probe never waits or signals.
    unsafe {
        OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, name)
            .map(|h| Owned::new(h))
            .is_ok()
    }
}

impl Activity {
    pub(super) fn update(&mut self, idle: bool, observe: bool) {
        if cfg!(any(test, feature = "screenshots")) {
            self.quiet = !idle;
        } else if idle {
            self.marker = None;
            self.quiet = observe && busy(BUSY);
        } else {
            if self.marker.is_none() {
                self.marker = hold(BUSY);
            }
            self.quiet = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_sessions_stay_quiet_until_the_last_one_finishes() {
        let id = windows::core::HSTRING::from(format!(
            "Local\\RESProducer.MediaBusy.Test.{}",
            std::process::id()
        ));
        let name = PCWSTR(id.as_ptr());
        let recording = hold(name).unwrap();
        let streaming = hold(name).unwrap();
        assert!(busy(name));
        drop(recording);
        assert!(busy(name));
        drop(streaming);
        assert!(!busy(name));
    }
}
