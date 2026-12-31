//! XTEST input on the private Xvfb display created by the package verifier.
use eframe::egui;
use std::process::Command;

pub(super) const BACKEND: &str = "XTest";

fn xdo(args: &[&str]) -> Result<String, String> {
    let result = Command::new("/usr/bin/xdotool")
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err(format!(
            "xdotool {} failed: {}",
            args[0],
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
}

fn window() -> Result<String, String> {
    let id = xdo(&[
        "search",
        "--all",
        "--onlyvisible",
        "--pid",
        &std::process::id().to_string(),
        "--name",
        "^OSXUtility$",
    ])?;
    id.parse::<u64>()
        .map_err(|_| "expected one visible application window")?;
    Ok(id)
}

pub(super) fn click(point: egui::Pos2, scale: f32) -> Result<(), String> {
    let id = window()?;
    let x = (point.x * scale).round() as i32;
    let y = (point.y * scale).round() as i32;
    xdo(&[
        "windowfocus",
        &id,
        "mousemove",
        "--window",
        &id,
        &x.to_string(),
        &y.to_string(),
    ])?;
    if xdo(&["getwindowfocus", "-f"])? != id {
        return Err("window did not receive X11 focus".into());
    }
    xdo(&["click", "1"])?;
    Ok(())
}

pub(super) fn type_text(text: &str) -> Result<(), String> {
    if xdo(&["getwindowfocus", "-f"])? != window()? {
        return Err("lost X11 focus".into());
    }
    xdo(&["key", "x", "BackSpace"])?;
    xdo(&["type", "--delay", "18", text])?;
    Ok(())
}
