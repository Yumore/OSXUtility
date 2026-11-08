use crate::platform;
use std::path::Path;
use std::process::Command;

pub fn scan_file(path: &str) -> Result<String, String> {
    let file = Path::new(path)
        .canonicalize()
        .map_err(|error| error.to_string())?;
    if !file.is_file() {
        return Err("Choose an existing file to scan.".to_owned());
    }
    let executable = platform::clamav_executable().ok_or("ClamAV clamscan is unavailable.")?;
    let output = Command::new(executable)
        .arg(file)
        .output()
        .map_err(|error| error.to_string())?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let code = output
        .status
        .code()
        .map_or("terminated by signal".to_owned(), |code| code.to_string());
    Ok(format!("Exit status: {code}\n{stdout}\n{stderr}"))
}
