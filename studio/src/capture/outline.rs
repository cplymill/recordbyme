//! Short, click-through feedback when the user chooses a capture source.
//! Draw only four narrow borders, never a screenshot of the selected app.
use super::Source;
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, POINT, RECT},
        Graphics::{
            Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Gdi::{
                CreateSolidBrush, DeleteObject, FillRect, GetDC, GetMonitorInfoW, HMONITOR,
                MONITORINFO, ReleaseDC, UpdateWindow,
            },
        },
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

impl Source {
    /// Passing a point also verifies that the selected window owns the
    /// pointed-at location. Occluded clicks must not reach cursor metadata.
    pub fn bounds(self, point: Option<POINT>) -> Option<RECT> {
        // SAFETY: borrowed capture handles are revalidated by Windows. Both
        // structures are sized as required and remain live throughout the calls.
        unsafe {
            match self {
                Source::Display(m) => {
                    let mut info = MONITORINFO {
                        cbSize: size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    GetMonitorInfoW(HMONITOR(m.as_raw_hmonitor()), &mut info)
                        .as_bool()
                        .then_some(info.rcMonitor)
                }
                Source::Window(w, pid) => {
                    let h = HWND(w.as_raw_hwnd());
                    if w.process_id().ok() != Some(pid)
                        || IsIconic(h).as_bool()
                        || point.is_some_and(|p| GetAncestor(WindowFromPoint(p), GA_ROOT) != h)
                    {
                        return None;
                    }
                    let mut rect = RECT::default();
                    if DwmGetWindowAttribute(
                        h,
                        DWMWA_EXTENDED_FRAME_BOUNDS,
                        (&raw mut rect).cast(),
                        size_of::<RECT>() as u32,
                    )
                    .is_err()
                    {
                        GetWindowRect(h, &mut rect).ok()?;
                    }
                    Some(rect)
                }
            }
        }
    }
}

fn edges(rect: RECT) -> Option<[[i32; 4]; 4]> {
    let w = rect.right.checked_sub(rect.left)?;
    let h = rect.bottom.checked_sub(rect.top)?;
    if !(16..=65536).contains(&w) || !(16..=65536).contains(&h) {
        return None;
    }
    let t = (w.min(h) / 270).clamp(3, 8);
    Some([
        [rect.left, rect.top, w, t],
        [rect.left, rect.bottom - t, w, t],
        [rect.left, rect.top + t, t, h - 2 * t],
        [rect.right - t, rect.top + t, t, h - 2 * t],
    ])
}

struct Edge(HWND);
impl Edge {
    fn create([x, y, w, h]: [i32; 4]) -> Option<Self> {
        // SAFETY: these four windows use the system static class without
        // callbacks. We own each returned HWND on this UI thread. A failed
        // exclusion or draw drops the window instead of leaving a blank box.
        unsafe {
            let win = Self(
                CreateWindowExW(
                    WS_EX_LAYERED
                        | WS_EX_NOACTIVATE
                        | WS_EX_TRANSPARENT
                        | WS_EX_TOOLWINDOW
                        | WS_EX_TOPMOST,
                    w!("STATIC"),
                    w!(""),
                    WS_POPUP,
                    x,
                    y,
                    w,
                    h,
                    None,
                    None,
                    None,
                    None,
                )
                .ok()?,
            );
            SetLayeredWindowAttributes(win.0, COLORREF(0), 245, LWA_ALPHA).ok()?;
            SetWindowDisplayAffinity(win.0, WDA_EXCLUDEFROMCAPTURE).ok()?;
            let _ = ShowWindow(win.0, SW_SHOWNOACTIVATE);
            let _ = UpdateWindow(win.0);
            let dc = GetDC(Some(win.0));
            if dc.is_invalid() {
                return None;
            }
            let brush = CreateSolidBrush(COLORREF(0x00b6e05e));
            let rect = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            let ok = !brush.is_invalid() && FillRect(dc, &rect, brush) != 0;
            if !brush.is_invalid() {
                let _ = DeleteObject(brush.into());
            }
            let _ = ReleaseDC(Some(win.0), dc);
            ok.then_some(win)
        }
    }
}
impl Drop for Edge {
    fn drop(&mut self) {
        // SAFETY: owned by this UI thread and destroyed exactly once.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}
#[derive(Default)]
pub struct Outline {
    edges: Vec<Edge>,
    until: Option<Instant>,
}
impl Outline {
    pub fn show(&mut self, source: Source) {
        self.clear();
        if cfg!(any(test, feature = "screenshots")) {
            return;
        }
        if let Some(rect) = source.bounds(None)
            && let Some(parts) = edges(rect)
            && let Some(windows) = parts
                .into_iter()
                .map(Edge::create)
                .collect::<Option<Vec<_>>>()
        {
            self.edges = windows;
            self.until = Some(Instant::now() + Duration::from_millis(780));
        }
    }
    pub fn tick(&mut self, ctx: &eframe::egui::Context) {
        if let Some(end) = self.until {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                self.clear()
            } else {
                ctx.request_repaint_after(left);
            }
        }
    }
    pub fn clear(&mut self) {
        self.until = None;
        self.edges.clear()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_is_within_the_selected_display_even_left_of_primary() {
        let r = RECT {
            left: -3840,
            top: -20,
            right: 0,
            bottom: 2140,
        };
        let lines = edges(r).unwrap();
        assert_eq!(lines[0], [-3840, -20, 3840, 8]);
        assert_eq!(lines[1], [-3840, 2132, 3840, 8]);
        for [x, y, w, h] in lines {
            assert!(x >= r.left && y >= r.top && x + w <= r.right && y + h <= r.bottom);
            assert!(w <= 8 || h <= 8);
        }
        assert!(
            edges(RECT {
                right: i32::MAX,
                ..r
            })
            .is_none()
        );
        assert!(edges(RECT::default()).is_none());
        assert!(edges(RECT { top: r.bottom, ..r }).is_none());
    }
    #[test]
    #[ignore = "requires a composited Windows desktop"]
    fn preview_outline_is_temporary_excluded_and_nonactivating() {
        let mut test = Outline::default();
        let rect = RECT {
            left: -30000,
            top: -30000,
            right: -29880,
            bottom: -29930,
        };
        // SAFETY: these tests only query their own offscreen UI controls.
        let handles = edges(rect).unwrap().map(|part| {
            let edge = Edge::create(part).unwrap();
            let hwnd = edge.0;
            let mut flags = 0u32;
            unsafe {
                GetWindowDisplayAffinity(hwnd, &mut flags).unwrap();
                assert_eq!(flags, WDA_EXCLUDEFROMCAPTURE.0);
                assert_ne!(
                    GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE.0,
                    0
                );
            }
            test.edges.push(edge);
            hwnd
        });
        test.until = Some(Instant::now());
        test.tick(&eframe::egui::Context::default());
        for hwnd in handles {
            assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool());
        }
    }
}
