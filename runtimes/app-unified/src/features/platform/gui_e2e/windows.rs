//! Use the input desktop only when the test window owns the foreground.
use eframe::egui;
use windows::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::ClientToScreen,
    UI::{
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::{GetCursorPos, GetForegroundWindow, SetCursorPos, WindowFromPoint},
    },
};

pub(super) const BACKEND: &str = "SendInput";

fn foreground() -> Result<HWND, String> {
    // GetActiveWindow is limited to this thread's input queue.
    let window = unsafe { GetActiveWindow() };
    if window.0 == 0 || unsafe { GetForegroundWindow() } != window {
        return Err("test window is not in the foreground".into());
    }
    Ok(window)
}

fn send(inputs: &[INPUT]) -> Result<(), String> {
    foreground()?;
    if unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) } != inputs.len() as u32 {
        return Err("SendInput did not deliver the entire batch".into());
    }
    Ok(())
}

pub(super) fn pointer_ready(
    visible: egui::Rect,
    scale: f32,
    hover: Option<egui::Pos2>,
) -> Result<bool, String> {
    let window = foreground()?;
    let mut actual = POINT::default();
    if !unsafe { GetCursorPos(&mut actual) }.as_bool() {
        return Err("GetCursorPos failed".into());
    }
    // A transient overlay may cover the center. Stay inside the same clipped control.
    for fraction in [0.5, 0.25, 0.75, 0.125, 0.875] {
        let point = egui::pos2(
            visible.left() + visible.width() * fraction,
            visible.center().y,
        );
        let mut pos = POINT {
            x: (point.x * scale).round() as i32,
            y: (point.y * scale).round() as i32,
        };
        if !unsafe { ClientToScreen(window, &mut pos) }.as_bool() {
            return Err("ClientToScreen failed".into());
        }
        if unsafe { WindowFromPoint(pos) } != window {
            continue;
        }
        if actual.x == pos.x && actual.y == pos.y && hover.is_some_and(|p| p.distance(point) <= 1.5)
        {
            return Ok(true);
        }
        if !unsafe { SetCursorPos(pos.x, pos.y) }.as_bool() {
            return Err("could not move the system pointer".into());
        }
        return Ok(false);
    }
    // No safe point yet. Wait for another frame under the existing per-control deadline.
    Ok(false)
}

pub(super) fn click(_: egui::Pos2, _: f32) -> Result<(), String> {
    send(
        &[MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP].map(|flag| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: flag,
                    ..Default::default()
                },
            },
        }),
    )
}

pub(super) fn type_text(text: &str) -> Result<(), String> {
    let mut keys = Vec::new();
    for ch in b"x\x08".iter().copied().chain(text.bytes()) {
        let key = match ch {
            8 => VK_BACK,
            b'.' => VK_OEM_PERIOD,
            b'a'..=b'z' => VIRTUAL_KEY(ch.to_ascii_uppercase() as u16),
            _ => return Err("unsupported test key".into()),
        };
        for flag in [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP] {
            keys.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: key,
                        dwFlags: flag,
                        ..Default::default()
                    },
                },
            });
        }
    }
    send(&keys)
}
