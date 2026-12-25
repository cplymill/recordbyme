//! Sample pointer metadata only while the active take is recording.
//! Never store desktop coordinates, keystrokes, or clicks outside the source.
use crate::{capture::Source, edit::CursorPoint};
use windows::Win32::{
    Foundation::{POINT, RECT},
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON},
        WindowsAndMessaging::*,
    },
};

fn location(r: RECT, p: POINT, [w, h]: [u32; 2]) -> Option<(f32, f32)> {
    if p.x < r.left || p.x >= r.right || p.y < r.top || p.y >= r.bottom || w == 0 || h == 0 {
        return None;
    }
    // Mirror the centered letterbox used by Compositor when a window resizes.
    let (rw, rh) = (
        r.right.checked_sub(r.left)? as f32,
        r.bottom.checked_sub(r.top)? as f32,
    );
    let (w, h) = (w as f32, h as f32);
    let scale = (w / rw).min(h / rh);
    Some((
        0.5 + ((p.x - r.left) as f32 - rw / 2.) * scale / w,
        0.5 + ((p.y - r.top) as f32 - rh / 2.) * scale / h,
    ))
}

#[derive(Default)]
pub struct Pointer {
    pub samples: Vec<CursorPoint>,
    buttons: [bool; 3],
    last_left: Option<(u64, f32, f32)>,
    shapes: Vec<(usize, &'static str)>,
}
impl Pointer {
    pub fn sample(&mut self, source: Source, ms: u64, dimensions: [u32; 2]) {
        let mut info = CURSORINFO {
            cbSize: size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: initialized CURSORINFO with the correct byte count. These
        // APIs inspect a shared cursor and the three mouse buttons only.
        let visible = unsafe { GetCursorInfo(&mut info) }.is_ok() && info.flags == CURSOR_SHOWING;
        let at = visible
            .then(|| source.bounds(Some(info.ptScreenPos)))
            .flatten()
            .and_then(|r| location(r, info.ptScreenPos, dimensions));
        let Some((cx, cy)) = at else {
            self.last_left = None;
            self.push(ms, None, "hidden", [false; 3]);
            return;
        };
        if self.shapes.is_empty() {
            self.shapes = [
                (IDC_IBEAM, "text"),
                (IDC_HAND, "pointer"),
                (IDC_CROSS, "crosshair"),
                (IDC_SIZEWE, "resize-ew"),
                (IDC_SIZENS, "resize-ns"),
                (IDC_NO, "not-allowed"),
                (IDC_SIZEALL, "open-hand"),
            ]
            .into_iter()
            .filter_map(|(id, kind)| {
                // SAFETY: the predefined shared cursor is owned by Windows.
                unsafe { LoadCursorW(None, id) }
                    .ok()
                    .map(|h| (h.0 as usize, kind))
            })
            .collect();
        }
        let kind = self
            .shapes
            .iter()
            .find(|(h, _)| *h == info.hCursor.0 as usize)
            .map_or("arrow", |&(_, name)| name);
        // SAFETY: GetAsyncKeyState takes a numeric button id, no pointers.
        let buttons = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
            .map(|b| unsafe { GetAsyncKeyState(i32::from(b.0)) } < 0);
        self.push(ms, Some((cx, cy)), kind, buttons);
    }
    fn push(&mut self, ms: u64, at: Option<(f32, f32)>, kind: &str, buttons: [bool; 3]) {
        let (cx, cy) = at.unwrap_or((0.5, 0.5));
        let mut event = "move";
        if at.is_some() {
            if self
                .samples
                .last()
                .is_none_or(|prev| prev.cursor_type == "hidden")
            {
                self.buttons = buttons;
            }
            for (i, &down) in buttons.iter().enumerate() {
                if down && !self.buttons[i] {
                    event = ["click", "right-click", "middle-click"][i];
                    if i == 0 {
                        if self.last_left.is_some_and(|(t, x, y)| {
                            ms.saturating_sub(t) <= 350 && (cx - x).hypot(cy - y) <= 0.04
                        }) {
                            event = "double-click";
                        }
                        self.last_left = Some((ms, cx, cy));
                    }
                    break;
                }
                if !down && self.buttons[i] {
                    event = "mouseup";
                }
            }
            self.buttons = buttons;
        }
        if let Some(last) = self.samples.last()
            && event == "move"
            && last.cursor_type == kind
            && last.cx == cx
            && last.cy == cy
            && (at.is_none() || ms as f64 - last.time_ms < 250.)
        {
            return;
        }
        // Stay below the editor's sidecar size and count limits even during
        // long sessions. Prefer clicks and visibility changes to plain moves.
        if self.samples.len() >= 350_000 {
            let mut moves = 0;
            self.samples.retain(|p| {
                if p.interaction_type != "move" || p.cursor_type == "hidden" {
                    return true;
                }
                moves += 1;
                moves % 2 == 1
            });
            if self.samples.len() >= 340_000 {
                let mut n = 0;
                self.samples.retain(|_| {
                    n += 1;
                    n % 2 == 1
                });
            }
        }
        self.samples.push(CursorPoint {
            time_ms: ms as f64,
            cx,
            cy,
            interaction_type: event.into(),
            cursor_type: kind.into(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn window_fit_is_letterboxed_and_offscreen_clicks_are_excluded() {
        let r = RECT {
            left: -200,
            top: 50,
            right: 0,
            bottom: 250,
        };
        assert_eq!(
            location(r, POINT { x: -200, y: 50 }, [800, 400]),
            Some((0.25, 0.))
        );
        assert_eq!(
            location(r, POINT { x: -100, y: 150 }, [800, 400]),
            Some((0.5, 0.5))
        );
        assert_eq!(location(r, POINT { x: 0, y: 115 }, [800, 400]), None);
        assert!(
            location(
                RECT {
                    left: i32::MIN,
                    right: i32::MAX,
                    top: 0,
                    bottom: 1080
                },
                POINT { x: 0, y: 50 },
                [800, 400]
            )
            .is_none()
        );
        let mut p = Pointer::default();
        let at = Some((0.25, 0.25));
        for (t, down) in [
            (0, false),
            (32, true),
            (65, true),
            (100, false),
            (200, true),
        ] {
            p.push(t, at, "pointer", [down, false, false]);
        }
        p.push(260, None, "hidden", [true; 3]);
        p.push(300, None, "hidden", [false; 3]);
        assert_eq!(p.samples.len(), 5);
        assert_eq!(p.samples[1].interaction_type, "click");
        assert_eq!(p.samples[3].interaction_type, "double-click");
        assert_eq!(p.samples[4].cursor_type, "hidden");
        p.push(340, at, "text", [true, false, false]);
        assert_eq!(p.samples[5].interaction_type, "move");
    }
}
