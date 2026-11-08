use image_capture::{codecs::png::PngEncoder, ImageEncoder, RgbaImage};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;
use xcap::Monitor;

const MAX_CAPTURE_PIXELS: u64 = 35_000_000;
const PREVIEW_WIDTH: u32 = 1600;
const PREVIEW_HEIGHT: u32 = 900;

#[derive(Clone)]
pub struct DisplayInfo {
    pub id: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
}

pub struct CaptureFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub preview_width: u32,
    pub preview_height: u32,
    pub preview_rgba: Vec<u8>,
}

pub fn displays() -> Result<Vec<DisplayInfo>, String> {
    let monitors = Monitor::all().map_err(|error| format!("Could not list displays: {error}"))?;
    let mut result = Vec::new();
    for monitor in monitors {
        let id = monitor
            .id()
            .map_err(|error| format!("Could not identify display: {error}"))?;
        let width = monitor.width().map_err(|error| error.to_string())?;
        let height = monitor.height().map_err(|error| error.to_string())?;
        let name = if cfg!(target_os = "macos") {
            monitor.name()
        } else {
            monitor.friendly_name()
        }
        .unwrap_or_else(|_| format!("Display {id}"));
        result.push(DisplayInfo {
            id,
            name,
            width,
            height,
        });
    }
    Ok(result)
}

pub fn capture_display(id: u32) -> Result<CaptureFrame, String> {
    let monitors = Monitor::all().map_err(|error| format!("Could not list displays: {error}"))?;
    let monitor = monitors
        .into_iter()
        .find(|monitor| monitor.id().ok() == Some(id))
        .ok_or_else(|| {
            "The selected display is no longer available. Refresh displays.".to_owned()
        })?;
    let pixels = u64::from(monitor.width().map_err(|error| error.to_string())?).saturating_mul(
        u64::from(monitor.height().map_err(|error| error.to_string())?),
    );
    if pixels == 0 || pixels > MAX_CAPTURE_PIXELS {
        return Err("The display resolution is outside the supported capture range.".to_owned());
    }
    let image = monitor
        .capture_image()
        .map_err(|error| format!("Capture failed. Check screen recording permission: {error}"))?;
    CaptureFrame::from_image(image)
}

impl CaptureFrame {
    fn from_image(image: RgbaImage) -> Result<Self, String> {
        let (width, height) = image.dimensions();
        let pixels = u64::from(width).saturating_mul(u64::from(height));
        if pixels == 0 || pixels > MAX_CAPTURE_PIXELS {
            return Err("The captured image is too large to display safely.".to_owned());
        }
        let preview = image_capture::imageops::thumbnail(&image, PREVIEW_WIDTH, PREVIEW_HEIGHT);
        let (preview_width, preview_height) = preview.dimensions();
        Ok(Self {
            width,
            height,
            rgba: image.into_raw(),
            preview_width,
            preview_height,
            preview_rgba: preview.into_raw(),
        })
    }
}

pub fn save_png(frame: &CaptureFrame, path: &Path) -> Result<String, String> {
    if !path
        .extension()
        .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("png"))
    {
        return Err("Choose a .png output filename.".to_owned());
    }
    if u64::try_from(frame.rgba.len()).ok()
        != u64::from(frame.width)
            .checked_mul(u64::from(frame.height))
            .and_then(|pixels| pixels.checked_mul(4))
    {
        return Err("Captured image data is incomplete.".to_owned());
    }
    let file = File::create_new(path)
        .map_err(|error| format!("Could not create new PNG file: {error}"))?;
    let mut writer = BufWriter::new(file);
    let result = PngEncoder::new(&mut writer)
        .write_image(
            &frame.rgba,
            frame.width,
            frame.height,
            image_capture::ColorType::Rgba8.into(),
        )
        .map_err(|error| error.to_string())
        .and_then(|_| writer.flush().map_err(|error| error.to_string()));
    drop(writer);
    if let Err(error) = result {
        let _ = fs::remove_file(path);
        return Err(format!("Could not save PNG: {error}"));
    }
    Ok(format!("Saved screenshot to {}.", path.display()))
}

#[cfg(test)]
mod tests {
    use super::{save_png, CaptureFrame};
    use image_capture::{Rgba, RgbaImage};
    use std::fs;

    #[test]
    fn saves_new_png_without_overwriting_existing_file() {
        let path = std::env::temp_dir().join(format!(
            "osxutility-screenshot-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let image = RgbaImage::from_pixel(2, 2, Rgba([255, 0, 0, 255]));
        let frame = CaptureFrame::from_image(image).unwrap();
        save_png(&frame, &path).unwrap();
        assert_eq!(image_capture::open(&path).unwrap().width(), 2);
        assert!(save_png(&frame, &path).is_err());
        fs::remove_file(path).unwrap();
    }
}
