//! The script must never be painted in the parent window. winit's
//! ContentProtected command has no result, so check the actual Windows flag
//! on the dedicated viewport before drawing even the script editor.
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM},
        System::Threading::GetCurrentThreadId,
        UI::WindowsAndMessaging::{
            EnumThreadWindows, GetWindowDisplayAffinity, GetWindowTextW, SetWindowDisplayAffinity,
            WDA_EXCLUDEFROMCAPTURE,
        },
    },
    core::BOOL,
};

pub(crate) const TITLE: &str = "RES Producer  ·  Teleprompter";

pub(super) fn protected() -> bool {
    // Studio and Quick Record can be open in different processes. Inspect
    // only our UI thread, never search the desktop or trust a cached HWND.
    let mut found: Option<HWND> = None;
    // SAFETY: EnumThreadWindows invokes find synchronously on this thread
    // and never retains the pointer to this stack variable.
    let complete = unsafe {
        EnumThreadWindows(
            GetCurrentThreadId(),
            Some(find),
            LPARAM(&raw mut found as isize),
        )
    };
    complete.as_bool() && found.is_some_and(exclude)
}

unsafe extern "system" fn find(hwnd: HWND, param: LPARAM) -> BOOL {
    // Leave room to distinguish an exact title from a longer prefix match.
    let mut title = [0; TITLE.len() + 2];
    // SAFETY: the window belongs to our enumerated thread. The buffer is
    // writable for its full length and is not retained.
    let len = unsafe { GetWindowTextW(hwnd, &mut title) };
    if len > 0
        && TITLE
            .encode_utf16()
            .eq(title.iter().copied().take(len as usize))
    {
        // SAFETY: protected() passed this live Option through EnumThreadWindows.
        let found = unsafe { &mut *(param.0 as *mut Option<HWND>) };
        // Ambiguous identity must keep the script hidden.
        return found.replace(hwnd).is_none().into();
    }
    true.into()
}

fn exclude(hwnd: HWND) -> bool {
    let mut affinity = 0;
    // SAFETY: hwnd is owned by this UI thread and the output points to a u32.
    unsafe {
        if GetWindowDisplayAffinity(hwnd, &mut affinity).is_ok()
            && affinity == WDA_EXCLUDEFROMCAPTURE.0
        {
            return true;
        }
        SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_ok()
            && GetWindowDisplayAffinity(hwnd, &mut affinity).is_ok()
            && affinity == WDA_EXCLUDEFROMCAPTURE.0
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires a composited Windows desktop, only creates blank offscreen windows"]
fn native_prompter_rechecks_protection_and_rejects_ambiguous_windows() {
    use crate::capture::{Feed, Source};
    use windows::{
        Win32::UI::WindowsAndMessaging::*,
        core::{HSTRING, w},
    };
    use windows_capture::window::Window;

    // SAFETY: these are blank offscreen controls owned by the test thread.
    // We set, inspect and destroy only those handles.
    unsafe {
        let create = |title: &str| {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                w!("STATIC"),
                &HSTRING::from(title),
                WS_POPUP | WS_VISIBLE,
                -9000,
                -9000,
                200,
                100,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        };
        let window = create(TITLE);
        let other = create(&format!("{TITLE} notes"));
        let source = Window::from_raw_hwnd(window.0);
        assert!(source.is_valid());
        assert!(
            Source::Window(source, std::process::id())
                .start(Feed::default())
                .is_err()
        );
        let mut affinity = 0;
        assert!(protected());
        GetWindowDisplayAffinity(window, &mut affinity).unwrap();
        assert_eq!(affinity, WDA_EXCLUDEFROMCAPTURE.0);
        GetWindowDisplayAffinity(other, &mut affinity).unwrap();
        assert_eq!(affinity, WDA_NONE.0);
        SetWindowDisplayAffinity(window, WDA_NONE).unwrap();
        let duplicate = create(TITLE);
        assert!(!protected());
        DestroyWindow(duplicate).unwrap();
        assert!(protected());
        GetWindowDisplayAffinity(window, &mut affinity).unwrap();
        assert_eq!(affinity, WDA_EXCLUDEFROMCAPTURE.0);
        DestroyWindow(window).unwrap();
        assert!(!protected());
        DestroyWindow(other).unwrap();
    }
}
