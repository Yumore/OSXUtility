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

pub(super) fn pointer_ready(point: egui::Pos2, scale: f32, hovered: bool) -> Result<bool, String> {
    let window = foreground()?;
    let mut pos = POINT {
        x: (point.x * scale).round() as i32,
        y: (point.y * scale).round() as i32,
    };
    let mut actual = POINT::default();
    unsafe {
        if !ClientToScreen(window, &mut pos).as_bool()
            || WindowFromPoint(pos) != window
            || !GetCursorPos(&mut actual).as_bool()
        {
            return Err("mouse target not reachable in the application window".into());
        }
        if actual.x == pos.x && actual.y == pos.y && hovered {
            return Ok(true);
        }
        if !SetCursorPos(pos.x, pos.y).as_bool() {
            return Err("could not move the system pointer".into());
        }
    }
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
