use serde::Serialize;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StartupSource {
    #[serde(rename = "registry-hkcu")]
    RegistryCurrentUser,
    #[serde(rename = "registry-hklm")]
    RegistryLocalMachine64,
    #[serde(rename = "registry-hklm")]
    RegistryLocalMachine32,
    #[serde(rename = "startup-folder")]
    StartupFolderUser,
    #[serde(rename = "startup-folder")]
    StartupFolderAllUsers,
    #[serde(rename = "task-scheduler")]
    ScheduledTask,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StartupImpact {
    High,
    Medium,
    Low,
    None,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupItem {
    pub id: String,
    pub name: String,
    pub display_name: String,
    pub command: String,
    pub location: String,
    pub source: StartupSource,
    /// `None` means Windows did not report the item's enabled state.
    pub enabled: Option<bool>,
    pub publisher: String,
    pub impact: StartupImpact,
    pub stale: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupScanReport {
    pub items: Vec<StartupItem>,
    pub warnings: Vec<String>,
    pub truncated: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupBootEntry {
    pub name: String,
    pub display_name: String,
    pub delay_ms: u64,
    /// Event Log data does not identify the startup mechanism.
    pub source: Option<StartupSource>,
    pub impact: StartupImpact,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupBootTrace {
    pub total_boot_ms: u64,
    pub last_boot_date: Option<String>,
    pub main_path_ms: u64,
    pub startup_apps_ms: u64,
    pub entries: Vec<StartupBootEntry>,
    pub available: bool,
    pub needs_admin: bool,
}

pub trait KuduStartupProvider: Send + Sync {
    fn scan(&self) -> Result<StartupScanReport, String>;

    fn boot_trace(&self) -> Result<StartupBootTrace, String> {
        Ok(StartupBootTrace::default())
    }

    fn set_enabled(&self, _item: &StartupItem, _enabled: bool) -> Result<(), String> {
        Err("启动项状态修改尚未由当前平台提供。".to_owned())
    }

    fn delete(&self, _item: &StartupItem) -> Result<(), String> {
        Err("启动项删除尚未由当前平台提供。".to_owned())
    }
}

pub const DISABLED_STARTUP_MISSING_GRACE_MS: u64 = 24 * 60 * 60 * 1000;

/// Advances a disabled startup record's missing-target timer and reports when
/// its grace period has elapsed. A live item or a target that is present
/// clears the timer so a transient uninstall/update does not erase recovery
/// data.
pub fn advance_disabled_startup_missing_since(
    now_ms: u64,
    missing_since_ms: Option<u64>,
    is_backed_by_live_item: bool,
    target_is_known_missing: bool,
) -> (Option<u64>, bool) {
    if is_backed_by_live_item || !target_is_known_missing {
        return (None, false);
    }
    let missing_since = missing_since_ms.unwrap_or(now_ms);
    (
        Some(missing_since),
        now_ms.saturating_sub(missing_since) >= DISABLED_STARTUP_MISSING_GRACE_MS,
    )
}

pub fn estimate_impact(name: &str, command: &str) -> StartupImpact {
    let combined = format!("{name} {command}").to_ascii_lowercase();
    if [
        "securityhealth",
        "windowsdefender",
        "securitycenter",
        "windows defender",
    ]
    .iter()
    .any(|term| combined.contains(term))
    {
        return StartupImpact::None;
    }
    if [
        "chrome", "discord", "teams", "ms-teams", "slack", "steam", "edge", "msedge", "docker",
    ]
    .iter()
    .any(|term| combined.contains(term))
    {
        return StartupImpact::High;
    }
    if [
        "spotify", "onedrive", "dropbox", "adobe", "notion", "zoom", "firefox",
    ]
    .iter()
    .any(|term| combined.contains(term))
    {
        return StartupImpact::Medium;
    }
    StartupImpact::Low
}

pub fn derive_display_name(name: &str, command: &str) -> String {
    if name
        .get(..13)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("electron.app."))
    {
        return name[13..].to_owned();
    }
    let target = startup_command_target(command);
    let executable_name = target
        .and_then(|path| path.rsplit(['\\', '/']).next())
        .and_then(|name| std::path::Path::new(name).file_stem())
        .and_then(|part| part.to_str())
        .unwrap_or("");
    if let Some((prefix, suffix)) = name.rsplit_once(['_', '-']) {
        if suffix.chars().count() >= 8 && suffix.chars().all(|ch| ch.is_ascii_hexdigit()) {
            if prefix.chars().count() > 20 && !executable_name.is_empty() {
                return friendly_executable_name(executable_name);
            }
            return prefix.replace(['_', '-'], " ");
        }
    }
    if name.contains(' ')
        || (name.chars().count() <= 30
            && name
                .chars()
                .all(|ch| ch.is_alphanumeric() || matches!(ch, '.' | '_' | '-')))
    {
        return name.to_owned();
    }
    if !executable_name.is_empty() {
        return friendly_executable_name(executable_name);
    }
    name.to_owned()
}

fn startup_command_target(command: &str) -> Option<&str> {
    let command = command.trim();
    if let Some(quoted) = command.strip_prefix('"') {
        return Some(&quoted[..quoted.find('"')?]);
    }
    let lower = command.to_ascii_lowercase();
    let mut offset = 0;
    while let Some(relative) = lower[offset..].find(".exe") {
        let end = offset + relative + 4;
        if end == command.len()
            || command[end..]
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_whitespace())
        {
            return Some(&command[..end]);
        }
        offset = end;
        if offset >= command.len() {
            break;
        }
    }
    command.split_whitespace().next()
}

fn friendly_executable_name(name: &str) -> String {
    for (exe, friendly) in [
        ("msedge", "Microsoft Edge"),
        ("chrome", "Google Chrome"),
        ("firefox", "Mozilla Firefox"),
        ("steam", "Steam"),
        ("discord", "Discord"),
        ("spotify", "Spotify"),
        ("teams", "Microsoft Teams"),
        ("ms-teams", "Microsoft Teams"),
        ("slack", "Slack"),
        ("notion", "Notion"),
        ("onedrive", "OneDrive"),
        ("googledrivefs", "Google Drive"),
        ("protondrive", "Proton Drive"),
        ("lghub_system_tray", "Logitech G HUB"),
        ("docker desktop", "Docker Desktop"),
    ] {
        if name.eq_ignore_ascii_case(exe) {
            return friendly.to_owned();
        }
    }
    let mut friendly = String::with_capacity(name.len() + 4);
    let mut previous = None;
    for character in name.chars() {
        if previous.is_some_and(|before: char| before.is_ascii_lowercase())
            && character.is_ascii_uppercase()
        {
            friendly.push(' ');
        }
        friendly.push(if matches!(character, '_' | '-') {
            ' '
        } else {
            character
        });
        previous = Some(character);
    }
    friendly.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn infer_publisher(command: &str) -> &'static str {
    let lower = command.to_ascii_lowercase();
    for (needle, publisher) in [
        ("google", "Google LLC"),
        ("\\microsoft\\", "Microsoft Corporation"),
        ("microsoft edge", "Microsoft Corporation"),
        ("\\msteams", "Microsoft Corporation"),
        ("onedrive", "Microsoft Corporation"),
        ("discord", "Discord Inc."),
        ("spotify", "Spotify AB"),
        ("steam", "Valve Corporation"),
        ("nvidia", "NVIDIA Corporation"),
        ("amd", "AMD"),
        ("radeon", "AMD"),
        ("intel", "Intel Corporation"),
        ("mozilla", "Mozilla Foundation"),
        ("firefox", "Mozilla Foundation"),
        ("notion", "Notion Labs"),
        ("slack", "Salesforce"),
        ("zoom", "Zoom Video Communications"),
        ("adobe", "Adobe Inc."),
        ("logitech", "Logitech"),
        ("lghub", "Logitech"),
        ("corsair", "Corsair"),
        ("icue", "Corsair"),
        ("razer", "Razer Inc."),
        ("docker", "Docker Inc."),
        ("proton", "Proton AG"),
        ("dropbox", "Dropbox Inc."),
        ("1password", "AgileBits Inc."),
        ("realtek", "Realtek"),
        ("hewlett", "HP Inc."),
        ("hp", "HP Inc."),
        ("dell", "Dell Technologies"),
        ("lenovo", "Lenovo"),
        ("asus", "ASUS"),
        ("clair", "Clair"),
    ] {
        if lower.contains(needle) {
            return publisher;
        }
    }
    "Unknown"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impact_prioritizes_security_exemption_and_known_heavy_apps() {
        assert_eq!(
            estimate_impact("SecurityHealth", "chrome.exe"),
            StartupImpact::None
        );
        assert_eq!(estimate_impact("Steam", "steam.exe"), StartupImpact::High);
        assert_eq!(
            estimate_impact("Dropbox", "dropbox.exe"),
            StartupImpact::Medium
        );
        assert_eq!(estimate_impact("Custom", "custom.exe"), StartupImpact::Low);
    }

    #[test]
    fn display_name_keeps_readable_names_and_extracts_generated_ones() {
        assert_eq!(
            derive_display_name("electron.app.Writer", "writer.exe"),
            "Writer"
        );
        assert_eq!(derive_display_name("My App", "x.exe"), "My App");
        assert_eq!(
            derive_display_name(
                "very-long-generated-entry-0123456789abcdef",
                "\"C:\\Apps\\my_app.exe\" --start"
            ),
            "my app"
        );
        assert_eq!(
            derive_display_name("???", r"C:\Apps\msedge.exe --startup"),
            "Microsoft Edge"
        );
        assert_eq!(
            derive_display_name("electron.app.writer", "writer.exe"),
            "writer"
        );
        assert_eq!(infer_publisher(r"C:\Program Files\AMD\app.exe"), "AMD");
        assert_eq!(
            infer_publisher(r"C:\Program Files\Slack\slack.exe"),
            "Salesforce"
        );
    }

    #[test]
    fn disabled_startup_missing_timer_starts_resets_and_expires_at_24_hours() {
        let grace = DISABLED_STARTUP_MISSING_GRACE_MS;
        assert_eq!(
            advance_disabled_startup_missing_since(1_000, None, false, true),
            (Some(1_000), false)
        );
        assert_eq!(
            advance_disabled_startup_missing_since(1_000 + grace - 1, Some(1_000), false, true),
            (Some(1_000), false)
        );
        assert_eq!(
            advance_disabled_startup_missing_since(1_000 + grace, Some(1_000), false, true),
            (Some(1_000), true)
        );
        assert_eq!(
            advance_disabled_startup_missing_since(1_000 + grace, Some(1_000), true, true),
            (None, false)
        );
        assert_eq!(
            advance_disabled_startup_missing_since(1_000 + grace, Some(1_000), false, false),
            (None, false)
        );
        assert_eq!(
            advance_disabled_startup_missing_since(1_000, Some(2_000), false, true),
            (Some(2_000), false)
        );
    }
}
