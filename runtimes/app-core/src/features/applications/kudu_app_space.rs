use crate::kudu_system_cleaner::{KuduAppSpaceInstalledProgram, KuduSystemCleanTargetResult};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduAppSpaceEntry {
    pub name: String,
    pub publisher: String,
    pub installed_size_bytes: Option<u64>,
    pub installed_program: bool,
    pub target_indices: Vec<usize>,
    pub cache_bytes: u64,
    pub item_count: usize,
}

pub fn build_app_space_entries(
    programs: &[KuduAppSpaceInstalledProgram],
    targets: &[KuduSystemCleanTargetResult],
) -> Vec<KuduAppSpaceEntry> {
    let mut entries: Vec<KuduAppSpaceEntry> = programs
        .iter()
        .map(|program| KuduAppSpaceEntry {
            name: program.name.clone(),
            publisher: program.publisher.clone(),
            installed_size_bytes: program.estimated_size_bytes,
            installed_program: true,
            ..KuduAppSpaceEntry::default()
        })
        .collect();
    for (index, target) in targets.iter().enumerate() {
        let Some(name) = app_space_owner(&target.subcategory) else {
            continue;
        };
        let matches: Vec<usize> = entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.installed_program && program_matches(&name, &entry.name))
            .map(|(index, _)| index)
            .collect();
        let entry_index = if matches.len() == 1 {
            matches[0]
        } else if let Some(index) = entries
            .iter()
            .position(|entry| !entry.installed_program && entry.name.eq_ignore_ascii_case(&name))
        {
            index
        } else {
            entries.push(KuduAppSpaceEntry {
                name,
                ..KuduAppSpaceEntry::default()
            });
            entries.len() - 1
        };
        let entry = &mut entries[entry_index];
        entry.target_indices.push(index);
        entry.cache_bytes = entry.cache_bytes.saturating_add(target.total_size_bytes);
        entry.item_count = entry.item_count.saturating_add(target.items.len());
    }
    entries.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| {
                left.publisher
                    .to_lowercase()
                    .cmp(&right.publisher.to_lowercase())
            })
    });
    entries
}

fn program_matches(owner: &str, program_name: &str) -> bool {
    if owner.eq_ignore_ascii_case(program_name) {
        return true;
    }
    let aliases: &[&str] = match owner {
        "VS Code" => &[
            "Microsoft Visual Studio Code",
            "Microsoft Visual Studio Code (User)",
        ],
        "Chrome" => &["Google Chrome"],
        "Edge" => &["Microsoft Edge"],
        "Firefox" => &["Mozilla Firefox"],
        "Steam Launcher" | "Steam" => &["Steam"],
        _ => &[],
    };
    aliases
        .iter()
        .any(|alias| alias.eq_ignore_ascii_case(program_name))
}

fn app_space_owner(subcategory: &str) -> Option<String> {
    let subcategory = subcategory.trim();
    let name = if let Some(name) = subcategory.strip_prefix("应用缓存：") {
        name.trim()
    } else if let Some(name) = subcategory.strip_prefix("游戏启动器：") {
        name.trim()
    } else if let Some(name) = subcategory.strip_suffix(" — Steam Shader Cache") {
        name.trim()
    } else if let Some(name) = subcategory.strip_suffix(" — Steam Redistributables") {
        name.trim()
    } else if subcategory.ends_with("Shader Cache") || subcategory.ends_with("Compute Cache") {
        subcategory
    } else {
        let cache_owner = subcategory.strip_suffix(" Cache")?;
        cache_owner
            .rsplit_once(" - ")
            .map_or(cache_owner, |(owner, _)| owner)
            .trim()
    };
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::build_app_space_entries;
    use crate::kudu_system_cleaner::{
        KuduAppSpaceInstalledProgram, KuduSystemCleanItem, KuduSystemCleanTargetResult,
    };

    fn target(name: &str, bytes: u64, count: usize) -> KuduSystemCleanTargetResult {
        KuduSystemCleanTargetResult {
            subcategory: name.to_owned(),
            total_size_bytes: bytes,
            items: vec![
                KuduSystemCleanItem {
                    id: "candidate".to_owned(),
                    subcategory: name.to_owned(),
                    path: "C:\\cache".to_owned(),
                    size_bytes: bytes,
                    modified_unix_ms: 0,
                    recency_cutoff_unix_ms: 0,
                    bypass_recency_cutoff: false,
                    selected: false,
                };
                count
            ],
            ..KuduSystemCleanTargetResult::default()
        }
    }

    #[test]
    fn app_space_projects_cache_targets_and_aggregates_owner_categories() {
        let targets = vec![
            target("应用缓存：VS Code", 100, 2),
            target("VS Code - Default Cache", 50, 1),
            target("NVIDIA Shader Cache", 25, 3),
            target("Windows Update Cleanup", 999, 7),
            target("游戏启动器：Steam", 40, 1),
            target("Portal 2 — Steam Redistributables", 10, 2),
        ];

        let entries = build_app_space_entries(&[], &targets);
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.name.as_str())
                .collect::<Vec<_>>(),
            ["NVIDIA Shader Cache", "Portal 2", "Steam", "VS Code"]
        );
        let vscode = entries
            .iter()
            .find(|entry| entry.name == "VS Code")
            .unwrap();
        assert_eq!(vscode.target_indices, [0, 1]);
        assert_eq!(vscode.cache_bytes, 150);
        assert_eq!(vscode.item_count, 3);
    }

    #[test]
    fn app_space_empty_and_system_only_scans_have_no_entries() {
        assert!(build_app_space_entries(&[], &[]).is_empty());
        assert!(build_app_space_entries(&[], &[target("Windows Temp Files", 12, 1)]).is_empty());
    }

    #[test]
    fn app_space_attaches_exact_aliases_and_keeps_installed_programs_without_cache() {
        let programs = vec![
            KuduAppSpaceInstalledProgram {
                name: "Microsoft Visual Studio Code (User)".to_owned(),
                publisher: "Microsoft Corporation".to_owned(),
                estimated_size_bytes: Some(4096),
            },
            KuduAppSpaceInstalledProgram {
                name: "Unrelated Editor 12.0".to_owned(),
                publisher: "Example".to_owned(),
                estimated_size_bytes: None,
            },
        ];
        let targets = [target("应用缓存：VS Code", 512, 1)];

        let entries = build_app_space_entries(&programs, &targets);
        let vscode = entries
            .iter()
            .find(|entry| entry.name == "Microsoft Visual Studio Code (User)")
            .unwrap();
        assert_eq!(vscode.publisher, "Microsoft Corporation");
        assert_eq!(vscode.installed_size_bytes, Some(4096));
        assert_eq!(vscode.cache_bytes, 512);
        assert_eq!(vscode.target_indices, [0]);
        let unrelated = entries
            .iter()
            .find(|entry| entry.name == "Unrelated Editor 12.0")
            .unwrap();
        assert!(unrelated.installed_program);
        assert_eq!(unrelated.cache_bytes, 0);
        assert_eq!(unrelated.installed_size_bytes, None);
    }

    #[test]
    fn ambiguous_installed_program_aliases_keep_a_separate_cache_owner() {
        let programs = [
            "Microsoft Visual Studio Code",
            "Microsoft Visual Studio Code (User)",
        ]
        .map(|name| KuduAppSpaceInstalledProgram {
            name: name.to_owned(),
            publisher: "Microsoft Corporation".to_owned(),
            estimated_size_bytes: Some(100),
        });
        let entries = build_app_space_entries(&programs, &[target("应用缓存：VS Code", 50, 1)]);

        assert_eq!(entries.len(), 3);
        assert!(entries.iter().any(|entry| {
            entry.name == "VS Code" && !entry.installed_program && entry.cache_bytes == 50
        }));
    }
}
