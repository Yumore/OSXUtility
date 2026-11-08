use crate::platform;
use serde_json::Value;
use std::process::Command;

#[derive(Clone)]
pub struct StoreResult {
    pub id: u64,
    pub name: String,
    pub version: String,
    pub developer: String,
}

pub fn search(input: &str) -> Result<Vec<StoreResult>, String> {
    let query = input.trim();
    if query.is_empty() || query.len() > 100 || query.chars().any(char::is_control) {
        return Err("Enter an App Store search term of 1–100 characters.".to_owned());
    }
    if !cfg!(target_os = "macos") {
        return Err("Mac App Store search requires macOS.".to_owned());
    }
    let curl = platform::curl_executable()
        .ok_or_else(|| "curl is unavailable on this system.".to_owned())?;
    let output = Command::new(curl)
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "3",
            "--connect-timeout",
            "5",
            "--max-time",
            "15",
            "--max-filesize",
            "4000000",
            "--get",
            "--data-urlencode",
            &format!("term={query}"),
            "--data-urlencode",
            "entity=macSoftware",
            "--data-urlencode",
            "media=software",
            "--data-urlencode",
            "country=us",
            "--data-urlencode",
            "limit=40",
            "https://itunes.apple.com/search",
        ])
        .output()
        .map_err(|error| format!("Could not search the Mac App Store: {error}"))?;
    if output.stdout.len() > 4_000_000 || output.stderr.len() > 4_000_000 {
        return Err("App Store response exceeded 4 MB.".to_owned());
    }
    if !output.status.success() {
        return Err(format!(
            "App Store search failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    parse_results(&output.stdout)
}

fn parse_results(bytes: &[u8]) -> Result<Vec<StoreResult>, String> {
    let json: Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("Could not parse App Store response: {error}"))?;
    let results = json
        .get("results")
        .and_then(Value::as_array)
        .ok_or_else(|| "App Store response has no results list.".to_owned())?;
    let mut parsed = Vec::new();
    for item in results.iter().take(40) {
        let (Some(id), Some(name)) = (
            item.get("trackId").and_then(Value::as_u64),
            item.get("trackName").and_then(Value::as_str),
        ) else {
            continue;
        };
        if id == 0 || name.trim().is_empty() {
            continue;
        }
        parsed.push(StoreResult {
            id,
            name: name.to_owned(),
            version: item
                .get("version")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            developer: item
                .get("artistName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        });
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mac_app_store_response_and_rejects_missing_results() {
        let result = parse_results(br#"{"resultCount":2,"results":[{"trackId":497799835,"trackName":"Xcode","version":"26.0","artistName":"Apple"},{"trackName":"incomplete"}]}"#).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].id, 497799835);
        assert_eq!(result[0].name, "Xcode");
        assert!(parse_results(br#"{"resultCount":0}"#).is_err());
    }
}
