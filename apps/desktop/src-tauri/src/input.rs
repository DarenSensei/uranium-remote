//! Remote input on the host (Sprint 3, task S3-5). From spike P4.
//!
//! The `InputGate` is the only code that calls `SendInput`. It does nothing unless the
//! host user allowed control for the current session. Windows itself blocks input into
//! the secure desktop (UAC, lock screen, Ctrl+Alt+Del) and into windows running as
//! administrator; this app does not try to get around that.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// One input event from the viewer. Coordinates are 0..1 over the shared (primary) screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "k", rename_all = "camelCase")]
pub enum InputEvent {
    Move { x: f32, y: f32 },
    /// 0 left, 1 middle, 2 right (DOM numbering).
    Button { button: u8, down: bool },
    /// Positive `dy` scrolls down, in wheel notches * 120 (Windows units).
    Wheel { dx: i32, dy: i32 },
    /// Windows virtual-key code.
    Key { vk: u16, down: bool },
    /// Text typed without Ctrl/Alt, sent as Unicode.
    Text { text: String },
}

pub const MAX_TEXT_CHARS: usize = 256;
pub const MAX_EVENTS_PER_BATCH: usize = 256;

/// Keys never forwarded: Windows keys (would open the host's Start menu) and Ctrl+Alt+Del
/// is impossible anyway. Everything else in 0x08..=0xFE is allowed.
fn vk_allowed(vk: u16) -> bool {
    (0x08..=0xFE).contains(&vk) && vk != 0x5B && vk != 0x5C
}

/// Pure checks shared by the Windows implementation and tests.
pub fn validate(e: &InputEvent) -> bool {
    match e {
        InputEvent::Move { x, y } => x.is_finite() && y.is_finite(),
        InputEvent::Button { button, .. } => *button <= 2,
        InputEvent::Wheel { dx, dy } => dx.abs() <= 120 * 50 && dy.abs() <= 120 * 50,
        InputEvent::Key { vk, .. } => vk_allowed(*vk),
        InputEvent::Text { text } => text.chars().count() <= MAX_TEXT_CHARS && !text.chars().any(|c| c.is_control()),
    }
}

/// Primary screen in virtual-desktop pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// 0..1 over `screen` to SendInput's 0..65535 space over `desk` (the virtual desktop).
pub fn to_absolute(screen: Rect, desk: Rect, x: f32, y: f32) -> (i32, i32) {
    let px = screen.x as f64 + (x.clamp(0.0, 1.0) as f64) * (screen.w - 1) as f64;
    let py = screen.y as f64 + (y.clamp(0.0, 1.0) as f64) * (screen.h - 1) as f64;
    let nx = (px - desk.x as f64 + 0.5) * 65536.0 / desk.w as f64;
    let ny = (py - desk.y as f64 + 0.5) * 65536.0 / desk.h as f64;
    (nx.clamp(0.0, 65535.0) as i32, ny.clamp(0.0, 65535.0) as i32)
}

pub struct InputGate {
    control_allowed: bool,
    held_keys: HashSet<u16>,
    held_buttons: HashSet<u8>,
}

impl InputGate {
    pub fn new(control_allowed: bool) -> Self {
        Self { control_allowed, held_keys: HashSet::new(), held_buttons: HashSet::new() }
    }

    /// Applies a batch. Returns how many events were applied.
    pub fn apply(&mut self, events: &[InputEvent]) -> usize {
        if !self.control_allowed {
            return 0;
        }
        let mut applied = 0;
        for e in events.iter().take(MAX_EVENTS_PER_BATCH) {
            if !validate(e) {
                continue;
            }
            match e {
                InputEvent::Key { vk, down: true } => {
                    self.held_keys.insert(*vk);
                }
                InputEvent::Key { vk, down: false } => {
                    self.held_keys.remove(vk);
                }
                InputEvent::Button { button, down: true } => {
                    self.held_buttons.insert(*button);
                }
                InputEvent::Button { button, down: false } => {
                    self.held_buttons.remove(button);
                }
                _ => {}
            }
            if imp::send(e) {
                applied += 1;
            }
        }
        applied
    }

    /// Lets go of anything still held. Called when a session ends for any reason.
    pub fn release_all(&mut self) {
        if !self.control_allowed {
            return;
        }
        for vk in std::mem::take(&mut self.held_keys) {
            imp::send(&InputEvent::Key { vk, down: false });
        }
        for button in std::mem::take(&mut self.held_buttons) {
            imp::send(&InputEvent::Button { button, down: false });
        }
    }
}

impl Drop for InputGate {
    fn drop(&mut self) {
        self.release_all();
    }
}

#[cfg(windows)]
mod imp {
    use super::{InputEvent, Rect, to_absolute};
    use std::mem::size_of;
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };

    fn rects() -> (Rect, Rect) {
        unsafe {
            let screen = Rect { x: 0, y: 0, w: GetSystemMetrics(SM_CXSCREEN), h: GetSystemMetrics(SM_CYSCREEN) };
            let desk = Rect {
                x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                y: GetSystemMetrics(SM_YVIRTUALSCREEN),
                w: GetSystemMetrics(SM_CXVIRTUALSCREEN),
                h: GetSystemMetrics(SM_CYVIRTUALSCREEN),
            };
            (screen, desk)
        }
    }

    fn mouse(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 },
            },
        }
    }

    fn key(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 },
            },
        }
    }

    fn is_extended(vk: u16) -> bool {
        // Arrows, Insert/Delete, Home/End, Page Up/Down, right Ctrl/Alt, Divide, NumLock.
        matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0xA3 | 0xA5 | 0x6F | 0x90)
    }

    pub fn send(e: &InputEvent) -> bool {
        let inputs: Vec<INPUT> = match e {
            InputEvent::Move { x, y } => {
                let (screen, desk) = rects();
                let (nx, ny) = to_absolute(screen, desk, *x, *y);
                vec![mouse(nx, ny, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK)]
            }
            InputEvent::Button { button, down } => {
                let flags = match (button, down) {
                    (0, true) => MOUSEEVENTF_LEFTDOWN,
                    (0, false) => MOUSEEVENTF_LEFTUP,
                    (1, true) => MOUSEEVENTF_MIDDLEDOWN,
                    (1, false) => MOUSEEVENTF_MIDDLEUP,
                    (2, true) => MOUSEEVENTF_RIGHTDOWN,
                    (2, false) => MOUSEEVENTF_RIGHTUP,
                    _ => return false,
                };
                vec![mouse(0, 0, 0, flags)]
            }
            InputEvent::Wheel { dx, dy } => {
                let mut v = Vec::new();
                if *dy != 0 {
                    v.push(mouse(0, 0, -dy, MOUSEEVENTF_WHEEL));
                }
                if *dx != 0 {
                    v.push(mouse(0, 0, *dx, MOUSEEVENTF_HWHEEL));
                }
                v
            }
            InputEvent::Key { vk, down } => {
                let scan = unsafe { MapVirtualKeyW(*vk as u32, MAPVK_VK_TO_VSC) } as u16;
                let mut flags = KEYBD_EVENT_FLAGS(0);
                if is_extended(*vk) {
                    flags |= KEYEVENTF_EXTENDEDKEY;
                }
                if !down {
                    flags |= KEYEVENTF_KEYUP;
                }
                vec![key(*vk, scan, flags)]
            }
            InputEvent::Text { text } => text
                .encode_utf16()
                .flat_map(|u| {
                    [key(0, u, KEYEVENTF_UNICODE), key(0, u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]
                })
                .collect(),
        };
        if inputs.is_empty() {
            return true;
        }
        let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
        sent as usize == inputs.len()
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn send(_: &super::InputEvent) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_only_gate_applies_nothing() {
        let mut gate = InputGate::new(false);
        let n = gate.apply(&[InputEvent::Move { x: 0.5, y: 0.5 }, InputEvent::Key { vk: 0x41, down: true }]);
        assert_eq!(n, 0);
        assert!(gate.held_keys.is_empty());
    }

    #[test]
    fn rejects_bad_events() {
        assert!(!validate(&InputEvent::Key { vk: 0x5B, down: true }), "Windows key");
        assert!(!validate(&InputEvent::Key { vk: 0x01, down: true }), "mouse button VK");
        assert!(!validate(&InputEvent::Move { x: f32::NAN, y: 0.0 }));
        assert!(!validate(&InputEvent::Button { button: 7, down: true }));
        assert!(!validate(&InputEvent::Text { text: "a\u{0003}".into() }));
        assert!(!validate(&InputEvent::Text { text: "x".repeat(300) }));
        assert!(validate(&InputEvent::Text { text: "Uranium ñé ✓".into() }));
        assert!(validate(&InputEvent::Key { vk: 0x0D, down: true }));
    }

    #[test]
    fn absolute_mapping_with_monitor_left_of_primary() {
        let screen = Rect { x: 0, y: 0, w: 1920, h: 1080 };
        let desk = Rect { x: -1920, y: 0, w: 3840, h: 1080 };
        let (x0, _) = to_absolute(screen, desk, 0.0, 0.0);
        let (x1, y1) = to_absolute(screen, desk, 1.0, 1.0);
        assert!((32760..=32780).contains(&x0), "primary starts half way: {x0}");
        assert!(x1 >= 65500 && y1 >= 65500);
        let (cx, _) = to_absolute(screen, desk, 2.0, 0.0);
        assert_eq!(cx, x1, "values above 1 are clamped");
    }

    #[test]
    fn parses_viewer_json() {
        let v: Vec<InputEvent> = serde_json::from_str(
            r#"[{"k":"move","x":0.25,"y":0.5},{"k":"button","button":0,"down":true},{"k":"text","text":"hi"}]"#,
        )
        .unwrap();
        assert_eq!(v.len(), 3);
    }
}
