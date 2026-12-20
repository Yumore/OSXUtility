use crate::{screenshots, screenshots_annotations::Annotation};
use image_capture::{codecs::png::PngEncoder, ImageEncoder};
use std::time::Duration;

fn run_ocr(
    executable: &std::path::Path,
    arguments: &[&std::ffi::OsStr],
    timeout: Duration,
) -> Result<app_integration::ProcessResult, String> {
    let spec = app_integration::CommandSpec {
        executable: executable.to_owned(),
        arguments: arguments.iter().map(|value| value.to_os_string()).collect(),
        working_directory: None,
        timeout,
        expected_sha256: None,
    };
    let output = app_integration::ProcessRunner
        .run_with_output_limits_redacted(
            &spec,
            &app_core::cancellation::CancellationToken::default(),
            1024 * 1024,
            16 * 1024,
        )
        .map_err(|error| error.to_string())?;
    if output.timed_out {
        return Err("Tesseract timed out.".into());
    }
    if output.stdout_truncated {
        return Err("Tesseract output exceeded 1 MiB.".into());
    }
    Ok(output)
}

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
    let output = run_ocr(
        &executable,
        &[
            image_file.path().as_os_str(),
            "-".as_ref(),
            "-l".as_ref(),
            language.as_ref(),
        ],
        Duration::from_secs(60),
    )?;
    if !output.succeeded() {
        let detail = output.stderr.trim().chars().take(400).collect::<String>();
        return Err(if detail.is_empty() {
            format!("Tesseract OCR exited with {:?}.", output.exit_code)
        } else {
            format!("Tesseract OCR failed: {detail}")
        });
    }
    let recognized = output.stdout.trim();
    Ok(recognized.chars().take(200_000).collect())
}

fn locate_tesseract() -> Result<std::path::PathBuf, String> {
    let mut candidates: Vec<_> = crate::platform::find_executable(
        if cfg!(windows) {
            "tesseract.exe"
        } else {
            "tesseract"
        },
        &[],
    )
    .into_iter()
    .collect();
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
    let mut probe_error = None;
    for candidate in candidates.into_iter().filter(|path| path.is_file()) {
        let output = run_ocr(&candidate, &["--version".as_ref()], Duration::from_secs(3));
        match output {
            Ok(output) if output.succeeded() => return Ok(candidate),
            Ok(_) => {}
            Err(error) => probe_error = Some(error),
        }
    }
    if let Some(error) = probe_error {
        return Err(format!("Tesseract version check failed: {error}"));
    }
    Err("Tesseract OCR is not installed. Install Tesseract and at least one language pack; English and Simplified Chinese are recommended.".to_owned())
}

fn available_languages(executable: &std::path::Path) -> Result<String, String> {
    let output = run_ocr(
        executable,
        &["--list-langs".as_ref()],
        Duration::from_secs(5),
    )?;
    if !output.succeeded() {
        return Err("Tesseract could not list its installed language data.".to_owned());
    }
    let listed = output.stdout;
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

#[cfg(unix)]
#[test]
fn ocr_times_out_and_limits_captured_output() {
    let error = run_ocr(
        std::path::Path::new("/bin/sleep"),
        &["5".as_ref()],
        Duration::from_millis(80),
    )
    .unwrap_err();
    assert!(error.contains("timed out"));
    let error = run_ocr(
        std::path::Path::new("/usr/bin/head"),
        &["-c".as_ref(), "1048577".as_ref(), "/dev/zero".as_ref()],
        Duration::from_secs(3),
    )
    .unwrap_err();
    assert!(error.contains("1 MiB"));
}
