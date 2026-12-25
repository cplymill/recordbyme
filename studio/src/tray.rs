//! One notification icon per recorder window. Windows calls the subclass
//! on the same UI thread as eframe. No pointers to Rust objects cross the ABI.
//! The menu can reveal the controls or stop existing outputs. It has no
//! command to open devices, start a recording, or go live.
use crate::style::tr;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, PCWSTR, w},
};

const ID: u32 = 0x5242;
const CALLBACK: u32 = WM_APP + 0x42;
// shellapi.h defines NIN_KEYSELECT as NIN_SELECT | NINF_KEY (0x1).
const KEY_SELECT: u32 = NIN_SELECT | 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Quick { paused: Option<bool> },
    Studio { recording: bool, streaming: bool },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Show,
    Pause,
    Resume,
    StopRecording,
    EndStream,
    Quit,
}

impl Status {
    fn actions(self) -> &'static [Action] {
        use Action::*;
        match self {
            Self::Quick {
                paused: Some(false),
            } => &[Show, Pause, StopRecording],
            Self::Quick { paused: Some(true) } => &[Show, Resume, StopRecording],
            Self::Studio {
                recording: true,
                streaming: true,
            } => &[Show, StopRecording, EndStream],
            Self::Studio {
                recording: true,
                streaming: false,
            } => &[Show, StopRecording],
            Self::Studio {
                recording: false,
                streaming: true,
            } => &[Show, EndStream],
            _ => &[Show, Quit],
        }
    }
    fn caption(self) -> &'static str {
        match self {
            Self::Quick { paused: Some(true) } => tr("Paused"),
            Self::Quick {
                paused: Some(false),
            } => tr("Recording"),
            Self::Quick { paused: None } => tr("Quick Record"),
            Self::Studio {
                recording: true,
                streaming: true,
            } => tr("Recording and streaming"),
            Self::Studio {
                recording: true, ..
            } => tr("Recording"),
            Self::Studio {
                streaming: true, ..
            } => tr("Streaming"),
            _ => "Studio",
        }
    }
}
impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Show => tr("Show controls"),
            Self::Pause => tr("Pause"),
            Self::Resume => tr("Resume"),
            Self::StopRecording => tr("Stop recording"),
            Self::EndStream => tr("Stop streaming"),
            Self::Quit => tr("Quit"),
        }
    }
}

// Each process hosts a single root window. Keep callbacks independent of
// app borrows, including when TrackPopupMenu runs a nested message loop.
thread_local! {
    static STATUS: Cell<Option<Status>> = const { Cell::new(None) };
    static MENU_OPEN: Cell<bool> = const { Cell::new(false) };
    static PENDING: Cell<Option<Action>> = const { Cell::new(None) };
    static ADDED: Cell<bool> = const { Cell::new(false) };
}

fn identity(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ID,
        ..Default::default()
    }
}

fn display(hwnd: HWND, status: Status, modify: bool) -> bool {
    let mut icon = identity(hwnd);
    icon.uFlags = NIF_ICON | NIF_TIP | NIF_SHOWTIP | NIF_MESSAGE;
    icon.uCallbackMessage = CALLBACK;
    let label = format!("RES Producer  ·  {}", status.caption());
    for (dst, c) in icon.szTip[..127].iter_mut().zip(label.encode_utf16()) {
        *dst = c;
    }
    // SAFETY: winresource embeds the shared application icon as integer
    // resource 1. The shell copies this stack value during the call.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return false;
        };
        let Ok(handle) = LoadIconW(
            Some(HINSTANCE(module.0)),
            PCWSTR(std::ptr::without_provenance(1)),
        ) else {
            return false;
        };
        icon.hIcon = handle;
        if modify && Shell_NotifyIconW(NIM_MODIFY, &icon).as_bool() {
            return true;
        }
        if !Shell_NotifyIconW(NIM_ADD, &icon).as_bool() {
            return false;
        }
        icon.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        if !Shell_NotifyIconW(NIM_SETVERSION, &icon).as_bool() {
            let _ = Shell_NotifyIconW(NIM_DELETE, &icon);
            return false;
        }
    }
    true
}
fn remove(hwnd: HWND) {
    // SAFETY: remove only this window's icon and this subclass.
    unsafe {
        if ADDED.replace(false) {
            let _ = Shell_NotifyIconW(NIM_DELETE, &identity(hwnd));
        }
        let _ = RemoveWindowSubclass(hwnd, Some(callback), ID as usize);
    }
    STATUS.set(None);
    PENDING.set(None);
}
fn menu(hwnd: HWND, point: WPARAM) -> Option<Action> {
    let state = STATUS.get()?;
    let actions = state.actions();
    let x = point.0 as i16 as i32;
    let y = (point.0 >> 16) as i16 as i32;
    // SAFETY: a temporary popup, owned by the root window on this UI
    // thread. The menu stores copies of the strings and is destroyed here.
    unsafe {
        let popup = CreatePopupMenu().ok()?;
        for (i, a) in actions.iter().enumerate() {
            let _ = AppendMenuW(popup, MF_STRING, i + 1, &HSTRING::from(a.label()));
        }
        let _ = SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(
            popup,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            x,
            y,
            None,
            hwnd,
            None,
        )
        .0;
        let _ = DestroyMenu(popup);
        // The menu may have processed WM_NCDESTROY in its nested loop.
        if STATUS.get() != Some(state) {
            return None;
        }
        // Settle the foreground change before opening another notification menu.
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        actions.get((id as usize).checked_sub(1)?).copied()
    }
}
unsafe extern "system" fn callback(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    explorer_restarted: usize,
) -> LRESULT {
    // SAFETY: Win32 supplies the subclassed HWND and executes the callback
    // on its owner thread. Parameters are scalar messages, never pointers.
    unsafe {
        if msg == WM_NCDESTROY {
            remove(hwnd);
        } else if explorer_restarted != 0 && msg as usize == explorer_restarted {
            ADDED.set(false);
            if let Some(state) = STATUS.get() {
                ADDED.set(display(hwnd, state, false));
            }
        } else if msg == CALLBACK && (lp.0 as u32 >> 16) == ID {
            let action = match lp.0 as u32 & 0xffff {
                WM_CONTEXTMENU if !MENU_OPEN.replace(true) => {
                    let selected = menu(hwnd, wp);
                    MENU_OPEN.set(false);
                    selected
                }
                NIN_SELECT | KEY_SELECT => Some(Action::Show),
                _ => None,
            };
            if let Some(action) = action {
                if action == Action::Quit {
                    let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                } else {
                    if action != Action::Show {
                        PENDING.set(Some(action));
                    }
                    if IsIconic(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                    }
                    let _ = SetForegroundWindow(hwnd);
                }
            }
            return LRESULT(0);
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

#[derive(Default)]
pub struct Tray {
    window: Option<HWND>,
    retry: Option<Instant>,
    label: Option<&'static str>,
}
impl Tray {
    pub fn poll(&mut self, frame: &eframe::Frame, status: Status) -> Option<Action> {
        if cfg!(any(test, feature = "screenshots")) {
            return None;
        }
        let RawWindowHandle::Win32(win) = frame.window_handle().ok()?.as_raw() else {
            return None;
        };
        self.update(HWND(win.hwnd.get() as *mut _), status)
    }
    fn update(&mut self, hwnd: HWND, status: Status) -> Option<Action> {
        let last = STATUS.get();
        if last.is_none() {
            // Windows may have destroyed and recreated the native window.
            self.window = None;
        }
        let action = PENDING
            .take()
            .filter(|a| last == Some(status) && status.actions().contains(a));
        let changed = last != Some(status) || self.label != Some(status.caption());
        if self.window == Some(hwnd) && !changed && ADDED.get() {
            return action;
        }
        if self.window == Some(hwnd) {
            STATUS.set(Some(status));
        }
        if self.retry.is_some_and(|t| Instant::now() < t) {
            return action;
        }
        self.retry = Some(Instant::now() + Duration::from_secs(10));
        if self.window != Some(hwnd) {
            if let Some(old) = self.window.take() {
                remove(old);
            }
            // SAFETY: borrowed current root window from this frame. Reference
            // data is the registered message number, no allocation to outlive.
            unsafe {
                let restart = RegisterWindowMessageW(w!("TaskbarCreated"));
                if !SetWindowSubclass(hwnd, Some(callback), ID as usize, restart as usize).as_bool()
                {
                    return action;
                }
            }
            self.window = Some(hwnd);
        }
        STATUS.set(Some(status));
        self.label = Some(status.caption());
        ADDED.set(display(hwnd, status, ADDED.get()));
        if ADDED.get() {
            self.retry = None;
        }
        action
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        if let Some(hwnd) = self.window.take()
            && STATUS.get().is_some()
        {
            remove(hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tray_actions_follow_actual_output_state() {
        use Action::*;
        for paused in [None, Some(true), Some(false)] {
            let status = Status::Quick { paused };
            let menu = status.actions();
            assert!(menu.contains(&Show));
            assert_eq!(menu.contains(&StopRecording), paused.is_some());
            assert_eq!(menu.contains(&Pause), paused == Some(false));
            assert_eq!(menu.contains(&Resume), paused == Some(true));
            assert_eq!(menu.contains(&Quit), paused.is_none());
            assert!(!menu.contains(&EndStream));
        }
        for recording in [false, true] {
            for streaming in [false, true] {
                let menu = Status::Studio {
                    recording,
                    streaming,
                }
                .actions();
                assert_eq!(menu.contains(&StopRecording), recording);
                assert_eq!(menu.contains(&EndStream), streaming);
                assert_eq!(menu.contains(&Quit), !recording && !streaming);
            }
        }
    }
    #[test]
    #[ignore = "requires the interactive Windows notification area"]
    fn icon_on_a_hidden_test_window_follows_state_and_is_removed() {
        // SAFETY: local hidden test window, destroyed on its creating thread.
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("RES Producer Tray Test"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let mut tray = Tray::default();
            let status = Status::Quick { paused: None };
            assert_eq!(tray.update(hwnd, status), None);
            assert!(ADDED.get());
            PENDING.set(Some(Action::StopRecording));
            let status = Status::Quick {
                paused: Some(false),
            };
            assert_eq!(tray.update(hwnd, status), None, "stale event");
            PENDING.set(Some(Action::StopRecording));
            assert_eq!(tray.update(hwnd, status), Some(Action::StopRecording));
            assert!(ADDED.get());
            drop(tray);
            assert!(!ADDED.get());
            assert!(STATUS.get().is_none());
            DestroyWindow(hwnd).unwrap();
        }
    }
}
