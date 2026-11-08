use crate::screenshots_annotations::{paint_annotations, Annotation};
use image_capture::{codecs::png::PngEncoder, ImageEncoder, RgbaImage};
use std::borrow::Cow;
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

pub struct CapturePreview {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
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

pub fn load_clipboard_image() -> Result<CaptureFrame, String> {
    let mut clipboard = arboard::Clipboard::new()
        .map_err(|error| format!("Could not open the system clipboard: {error}"))?;
    let image = clipboard
        .get_image()
        .map_err(|error| format!("The clipboard does not contain a readable image: {error}"))?;
    let width = u32::try_from(image.width)
        .map_err(|_| "The clipboard image is too large to display safely.".to_owned())?;
    let height = u32::try_from(image.height)
        .map_err(|_| "The clipboard image is too large to display safely.".to_owned())?;
    let pixels = u64::from(width).saturating_mul(u64::from(height));
    if pixels == 0 || pixels > MAX_CAPTURE_PIXELS {
        return Err("The clipboard image is too large to display safely.".to_owned());
    }
    let rgba = RgbaImage::from_raw(width, height, image.bytes.into_owned())
        .ok_or_else(|| "The clipboard image has incomplete pixel data.".to_owned())?;
    CaptureFrame::from_image(rgba)
}

pub fn copy_to_clipboard(
    frame: &CaptureFrame,
    selection: Option<[f32; 4]>,
    annotations: &[Annotation],
) -> Result<String, String> {
    let (width, height, pixels) = rendered_pixels(frame, selection, annotations)?;
    let mut clipboard = arboard::Clipboard::new()
        .map_err(|error| format!("Could not open the system clipboard: {error}"))?;
    clipboard
        .set_image(arboard::ImageData {
            width: width as usize,
            height: height as usize,
            bytes: Cow::Owned(pixels.into_owned()),
        })
        .map_err(|error| format!("Could not copy the image: {error}"))?;
    Ok(format!("Copied {width} × {height} image to the clipboard."))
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
    save_png_region(frame, path, None)
}

pub fn save_png_region(
    frame: &CaptureFrame,
    path: &Path,
    selection: Option<[f32; 4]>,
) -> Result<String, String> {
    save_png_annotated(frame, path, selection, &[])
}

pub fn save_png_annotated(
    frame: &CaptureFrame,
    path: &Path,
    selection: Option<[f32; 4]>,
    annotations: &[Annotation],
) -> Result<String, String> {
    if !path
        .extension()
        .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("png"))
    {
        return Err("Choose a .png output filename.".to_owned());
    }
    let (width, height, pixels) = rendered_pixels(frame, selection, annotations)?;
    let file = File::create_new(path)
        .map_err(|error| format!("Could not create new PNG file: {error}"))?;
    let mut writer = BufWriter::new(file);
    let result = PngEncoder::new(&mut writer)
        .write_image(
            &pixels,
            width,
            height,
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

pub(crate) fn rendered_pixels<'a>(
    frame: &'a CaptureFrame,
    selection: Option<[f32; 4]>,
    annotations: &[Annotation],
) -> Result<(u32, u32, Cow<'a, [u8]>), String> {
    let (width, height, pixels) = selected_pixels(frame, selection)?;
    if annotations.is_empty() {
        return Ok((width, height, pixels));
    }
    let offset = if let Some(region) = selection {
        let (left, top, _, _) = selection_pixels(region, frame.width, frame.height)?;
        [left, top]
    } else {
        [0, 0]
    };
    let mut output = pixels.into_owned();
    paint_annotations(
        &mut output,
        width,
        height,
        frame.width,
        frame.height,
        offset,
        annotations,
    );
    Ok((width, height, Cow::Owned(output)))
}

pub fn preview_output(
    frame: &CaptureFrame,
    selection: Option<[f32; 4]>,
    annotations: &[Annotation],
) -> Result<CapturePreview, String> {
    let (width, height, pixels) = rendered_pixels(frame, selection, annotations)?;
    let image = RgbaImage::from_raw(width, height, pixels.into_owned())
        .ok_or_else(|| "The selected image region is incomplete.".to_owned())?;
    let preview = image_capture::imageops::thumbnail(&image, PREVIEW_WIDTH, PREVIEW_HEIGHT);
    let (width, height) = preview.dimensions();
    Ok(CapturePreview {
        width,
        height,
        rgba: preview.into_raw(),
    })
}

fn selected_pixels(
    frame: &CaptureFrame,
    selection: Option<[f32; 4]>,
) -> Result<(u32, u32, Cow<'_, [u8]>), String> {
    if u64::try_from(frame.rgba.len()).ok()
        != u64::from(frame.width)
            .checked_mul(u64::from(frame.height))
            .and_then(|pixels| pixels.checked_mul(4))
    {
        return Err("Captured image data is incomplete.".to_owned());
    }
    if let Some(selection) = selection {
        let (left, top, right, bottom) = selection_pixels(selection, frame.width, frame.height)?;
        let width = right - left;
        let height = bottom - top;
        let mut cropped = Vec::with_capacity(width as usize * height as usize * 4);
        for row in top..bottom {
            let start = (row as usize * frame.width as usize + left as usize) * 4;
            cropped.extend_from_slice(&frame.rgba[start..start + width as usize * 4]);
        }
        Ok((width, height, Cow::Owned(cropped)))
    } else {
        Ok((frame.width, frame.height, Cow::Borrowed(&frame.rgba)))
    }
}

fn selection_pixels(
    selection: [f32; 4],
    width: u32,
    height: u32,
) -> Result<(u32, u32, u32, u32), String> {
    let [x0, y0, x1, y1] = selection;
    if !selection
        .iter()
        .all(|value| value.is_finite() && (0.0..=1.0).contains(value))
        || x0 >= x1
        || y0 >= y1
    {
        return Err("Choose a valid screenshot region.".to_owned());
    }
    let left = (x0 * width as f32).floor() as u32;
    let top = (y0 * height as f32).floor() as u32;
    let right = (x1 * width as f32).ceil() as u32;
    let bottom = (y1 * height as f32).ceil() as u32;
    if right <= left || bottom <= top || right > width || bottom > height {
        return Err("The screenshot region is empty or outside the image.".to_owned());
    }
    Ok((left, top, right, bottom))
}

#[cfg(test)]
mod tests {
    use super::{save_png, save_png_region, selection_pixels, CaptureFrame};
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

    #[test]
    fn crops_selected_region_and_rejects_invalid_bounds() {
        let path = std::env::temp_dir().join(format!(
            "osxutility-screenshot-crop-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let image = RgbaImage::from_fn(4, 4, |x, y| Rgba([x as u8, y as u8, 0, 255]));
        let frame = CaptureFrame::from_image(image).unwrap();
        save_png_region(&frame, &path, Some([0.25, 0.25, 0.75, 0.75])).unwrap();
        let output = image_capture::open(&path).unwrap().to_rgba8();
        assert_eq!(output.dimensions(), (2, 2));
        assert_eq!(output.get_pixel(0, 0).0, [1, 1, 0, 255]);
        assert!(selection_pixels([0.8, 0.0, 0.2, 1.0], 4, 4).is_err());
        fs::remove_file(path).unwrap();
    }
}
