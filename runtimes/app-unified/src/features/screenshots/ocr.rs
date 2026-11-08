use crate::{screenshots, screenshots_annotations::Annotation};
use image_capture::{codecs::png::PngEncoder, ImageEncoder};
use std::process::Command;

pub fn recognize(
    frame: &screenshots::CaptureFrame,
    selection: Option<[f32; 4]>,
    annotations: &[Annotation],
) -> Result<String, String> {
    let executable = locate_tesseract()?;
    let (width, height, pixels) = screenshots::rendered_pixels(frame, selection, annotations)?;
    let mut image_file = tempfile::Builder::new()
        .prefix("osxutility-ocr-")
        .suffix(".png")
        .tempfile()
        .map_err(|error| format!("Could not create a private OCR image file: {error}"))?;
    PngEncoder::new(image_file.as_file_mut())
        .write_image(
            &pixels,
            width,
            height,
            image_capture::ColorType::Rgba8.into(),
        )
        .map_err(|error| format!("Could not encode the OCR image: {error}"))?;
    image_file
        .as_file_mut()
        .sync_all()
        .map_err(|error| format!("Could not flush the OCR image: {error}"))?;

    let language = available_languages(&executable)?;
    let output = Command::new(&executable)
        .arg(image_file.path())
        .arg("-")
        .arg("-l")
        .arg(language.as_str())
        .output()
        .map_err(|error| format!("Could not start Tesseract OCR: {error}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        let detail = detail.trim().chars().take(400).collect::<String>();
        return Err(if detail.is_empty() {
            format!("Tesseract OCR exited with {}.", output.status)
        } else {
            format!("Tesseract OCR failed: {detail}")
        });
    }
    let recognized = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Ok(recognized.chars().take(200_000).collect())
}

fn locate_tesseract() -> Result<std::path::PathBuf, String> {
    let mut candidates = vec![std::path::PathBuf::from("tesseract")];
    #[cfg(target_os = "macos")]
    candidates.extend([
        "/opt/homebrew/bin/tesseract".into(),
        "/usr/local/bin/tesseract".into(),
        "/opt/local/bin/tesseract".into(),
    ]);
    #[cfg(target_os = "linux")]
    candidates.extend([
        "/usr/bin/tesseract".into(),
        "/usr/local/bin/tesseract".into(),
    ]);
    #[cfg(target_os = "windows")]
    {
        for variable in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(directory) = std::env::var_os(variable) {
                candidates.push(
                    std::path::PathBuf::from(directory)
                        .join("Tesseract-OCR")
                        .join("tesseract.exe"),
                );
            }
        }
    }
    candidates.dedup();
    for candidate in candidates {
        let output = Command::new(&candidate).arg("--version").output();
        if output.is_ok_and(|output| output.status.success()) {
            return Ok(candidate);
        }
    }
    Err("Tesseract OCR is not installed. Install Tesseract and at least one language pack; English and Simplified Chinese are recommended.".to_owned())
}

fn available_languages(executable: &std::path::Path) -> Result<String, String> {
    let output = Command::new(executable)
        .arg("--list-langs")
        .output()
        .map_err(|error| format!("Could not list Tesseract languages: {error}"))?;
    if !output.status.success() {
        return Err("Tesseract could not list its installed language data.".to_owned());
    }
    let listed = String::from_utf8_lossy(&output.stdout);
    let languages: Vec<&str> = listed
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && line
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '_')
        })
        .collect();
    if languages.is_empty() {
        return Err(
            "Tesseract has no installed language data. Install at least one trained language pack."
                .to_owned(),
        );
    }
    let language = match (languages.contains(&"chi_sim"), languages.contains(&"eng")) {
        (true, true) => "chi_sim+eng",
        (true, false) => "chi_sim",
        (false, true) => "eng",
        (false, false) => languages[0],
    };
    Ok(language.to_owned())
}
