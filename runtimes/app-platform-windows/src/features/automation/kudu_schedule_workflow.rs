use app_core::kudu_schedule::KuduScheduleTaskType;
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::OnceLock;

const SYSTEM_RULES: &str = include_str!("../../../resources/kudu-system-win32.json");
const APP_RULES: &str = include_str!("../../../resources/kudu-app-cleaner-win32.json");

/// Classifies the subcategory names produced by the Rust cleaner into the legacy
/// Kudu scheduled-task groups. Unknown names fail closed and are never cleaned.
pub fn kudu_schedule_cleaner_subcategory_matches(
    task: KuduScheduleTaskType,
    subcategory: &str,
) -> bool {
    match task {
        KuduScheduleTaskType::CleanerSystem => system_categories().contains(subcategory),
        KuduScheduleTaskType::CleanerBrowsers => browser_category(subcategory),
        KuduScheduleTaskType::CleanerApps => app_categories().contains(subcategory),
        KuduScheduleTaskType::CleanerGaming => {
            subcategory.starts_with("游戏启动器：")
                || subcategory.ends_with(" — Steam Shader Cache")
                || subcategory.ends_with(" — Steam Redistributables")
        }
        _ => false,
    }
}

fn system_categories() -> &'static BTreeSet<String> {
    static CATEGORIES: OnceLock<BTreeSet<String>> = OnceLock::new();
    CATEGORIES.get_or_init(|| {
        let Ok(value) = serde_json::from_str::<Value>(SYSTEM_RULES) else {
            return BTreeSet::new();
        };
        let mut categories = BTreeSet::new();
        for collection in ["cleanTargets", "singleFileTargets"] {
            if let Some(items) = value.get(collection).and_then(Value::as_array) {
                categories.extend(items.iter().filter_map(|item| {
                    item.get("subcategory")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                }));
            }
        }
        categories
    })
}

fn app_categories() -> &'static BTreeSet<String> {
    static CATEGORIES: OnceLock<BTreeSet<String>> = OnceLock::new();
    CATEGORIES.get_or_init(|| {
        let Ok(value) = serde_json::from_str::<Value>(APP_RULES) else {
            return BTreeSet::new();
        };
        value
            .get("apps")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|item| item.get("name").and_then(Value::as_str))
            .map(|name| format!("应用缓存：{name}"))
            .collect()
    })
}

fn browser_category(subcategory: &str) -> bool {
    const BROWSER_LABELS: [&str; 18] = [
        "Chrome",
        "Edge",
        "Brave",
        "Vivaldi",
        "Opera",
        "Opera GX",
        "Arc",
        "Chromium",
        "Thorium",
        "Supermium",
        "Helium",
        "Cromite",
        "CatsXP",
        "Firefox",
        "LibreWolf",
        "Waterfox",
        "Floorp",
        "Safari",
    ];
    BROWSER_LABELS.iter().any(|label| {
        subcategory
            .strip_prefix(label)
            .is_some_and(|suffix| suffix.starts_with(" - ") && suffix.ends_with(" Cache"))
    })
}

#[cfg(test)]
mod tests {
    use super::kudu_schedule_cleaner_subcategory_matches as matches;
    use app_core::kudu_schedule::KuduScheduleTaskType as Task;

    #[test]
    fn categories_are_matched_only_to_their_schedule_group() {
        assert!(matches(Task::CleanerSystem, "Windows Logs"));
        assert!(!matches(Task::CleanerApps, "Windows Logs"));
        assert!(matches(Task::CleanerBrowsers, "Chrome - Default Cache"));
        assert!(!matches(Task::CleanerSystem, "Chrome - Default Cache"));
        assert!(matches(Task::CleanerApps, "应用缓存：Discord"));
        assert!(matches(Task::CleanerGaming, "游戏启动器：Steam Launcher"));
        assert!(matches(
            Task::CleanerGaming,
            "Team Fortress 2 — Steam Shader Cache"
        ));
        assert!(matches(
            Task::CleanerGaming,
            "Team Fortress 2 — Steam Redistributables"
        ));
        assert!(!matches(Task::CleanerGaming, "应用缓存：Steam"));
        assert!(!matches(Task::CleanerSystem, "unknown category"));
    }
}
