#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KuduCveSeverity {
    Critical,
    High,
    Medium,
    Low,
    None,
}

impl KuduCveSeverity {
    pub fn parse(value: &str) -> Self {
        match value {
            "critical" => Self::Critical,
            "high" => Self::High,
            "medium" => Self::Medium,
            "low" => Self::Low,
            _ => Self::None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Critical => "critical",
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
            Self::None => "none",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct KuduCveVulnerability {
    pub id: i64,
    pub cve_id: String,
    pub app_name: String,
    pub installed_version: String,
    pub severity: KuduCveSeverity,
    pub cvss_score: Option<f32>,
    pub fixed_in: Option<String>,
    pub description: Option<String>,
    pub first_detected_at: String,
    pub last_scanned_at: String,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct KuduCveSummary {
    pub critical: usize,
    pub high: usize,
    pub medium: usize,
    pub low: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KuduCvePageResult {
    pub vulnerabilities: Vec<KuduCveVulnerability>,
    pub summary: KuduCveSummary,
    pub total: usize,
    pub has_next_page: bool,
    pub library_size: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduCveQuery {
    pub page: usize,
    /// `all`, `critical`, or `high` are the filters exposed by the original UI.
    pub severity: String,
    pub search: String,
}

pub trait KuduCveScannerProvider: Send + Sync {
    fn fetch(&self, query: &KuduCveQuery) -> Result<KuduCvePageResult, String>;
}

pub fn filter_false_positives(entries: Vec<KuduCveVulnerability>) -> Vec<KuduCveVulnerability> {
    let filtered = entries
        .into_iter()
        .filter(|entry| !is_likely_false_positive(entry))
        .collect::<Vec<_>>();
    deduplicate_cves(filtered)
}

pub fn summarize(entries: &[KuduCveVulnerability]) -> KuduCveSummary {
    let mut summary = KuduCveSummary::default();
    for entry in entries {
        match entry.severity {
            KuduCveSeverity::Critical => summary.critical += 1,
            KuduCveSeverity::High => summary.high += 1,
            KuduCveSeverity::Medium => summary.medium += 1,
            KuduCveSeverity::Low => summary.low += 1,
            KuduCveSeverity::None => {}
        }
    }
    summary
}

pub fn is_version_at_least(installed: &str, fixed_in: &str) -> bool {
    let installed = parse_distro_version(installed);
    let fixed = parse_distro_version(fixed_in);
    if installed.epoch != fixed.epoch {
        return installed.epoch > fixed.epoch;
    }
    let upstream = compare_numeric_versions(
        &normalize_upstream(installed.upstream),
        &normalize_upstream(fixed.upstream),
    );
    if upstream != std::cmp::Ordering::Equal {
        return upstream == std::cmp::Ordering::Greater;
    }
    compare_revisions(installed.revision, fixed.revision) != std::cmp::Ordering::Less
}

#[derive(Debug)]
struct ParsedVersion<'a> {
    epoch: u64,
    upstream: &'a str,
    revision: &'a str,
}

fn parse_distro_version(version: &str) -> ParsedVersion<'_> {
    let value = version.trim();
    let (epoch, value) = match value.split_once(':') {
        Some((epoch, rest))
            if !epoch.is_empty() && epoch.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            (epoch.parse().unwrap_or(0), rest)
        }
        _ => (0, value),
    };
    match value.rsplit_once('-') {
        Some((upstream, revision)) if !upstream.is_empty() => ParsedVersion {
            epoch,
            upstream,
            revision,
        },
        _ => ParsedVersion {
            epoch,
            upstream: value,
            revision: "",
        },
    }
}

fn normalize_upstream(version: &str) -> String {
    if let Some((_, true_upstream)) = version.split_once("+really") {
        return true_upstream
            .split(['+', '~'])
            .next()
            .unwrap_or(true_upstream)
            .to_owned();
    }
    version
        .split(['+', '~'])
        .next()
        .unwrap_or(version)
        .to_owned()
}

fn compare_numeric_versions(left: &str, right: &str) -> std::cmp::Ordering {
    let left = numeric_components(left);
    let right = numeric_components(right);
    compare_component_lists(&left, &right)
}

fn numeric_components(value: &str) -> Vec<u64> {
    value
        .split('.')
        .map(|component| {
            let digits = component
                .chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>();
            digits.parse().unwrap_or(0)
        })
        .collect()
}

fn compare_component_lists(left: &[u64], right: &[u64]) -> std::cmp::Ordering {
    for index in 0..left.len().max(right.len()) {
        match left
            .get(index)
            .copied()
            .unwrap_or(0)
            .cmp(&right.get(index).copied().unwrap_or(0))
        {
            std::cmp::Ordering::Equal => {}
            ordering => return ordering,
        }
    }
    std::cmp::Ordering::Equal
}

fn compare_revisions(left: &str, right: &str) -> std::cmp::Ordering {
    if left.is_empty() && right.is_empty() {
        return std::cmp::Ordering::Equal;
    }
    if left.is_empty() {
        return std::cmp::Ordering::Less;
    }
    if right.is_empty() {
        return std::cmp::Ordering::Greater;
    }
    let left = digit_sequences(left);
    let right = digit_sequences(right);
    compare_component_lists(&left, &right)
}

fn digit_sequences(value: &str) -> Vec<u64> {
    let mut result = Vec::new();
    let mut current = String::new();
    for character in value.chars() {
        if character.is_ascii_digit() {
            current.push(character);
        } else if !current.is_empty() {
            result.push(current.parse().unwrap_or(0));
            current.clear();
        }
    }
    if !current.is_empty() {
        result.push(current.parse().unwrap_or(0));
    }
    result
}

fn is_likely_false_positive(entry: &KuduCveVulnerability) -> bool {
    let app = entry.app_name.to_ascii_lowercase();
    let cve = entry.cve_id.to_ascii_uppercase();

    if (cve.contains("2019-1010022")
        || cve.contains("2019-1010023")
        || cve.contains("2019-1010024")
        || cve.contains("2019-1010025"))
        && app.starts_with("libc")
    {
        return true;
    }
    if (cve.contains("2016-20013") || cve.contains("2010-4756")) && app.starts_with("libc") {
        return true;
    }
    if is_misattributed_package(&app) {
        return true;
    }
    if let Some(fixed_in) = entry.fixed_in.as_deref() {
        if !entry.installed_version.is_empty()
            && is_version_at_least(&entry.installed_version, fixed_in)
        {
            return true;
        }
        if !entry.installed_version.is_empty()
            && is_cross_version_branch(&app, &entry.installed_version, fixed_in)
        {
            return true;
        }
    } else if let Some(year) = cve_year(&cve) {
        if current_year().saturating_sub(year) > 7 {
            return true;
        }
    }
    false
}

fn is_misattributed_package(app: &str) -> bool {
    if app.starts_with("php-pear") || app == "bash-completion" {
        return true;
    }
    if [
        "git-man",
        "git-doc",
        "git-el",
        "git-email",
        "git-gui",
        "git-mediawiki",
        "git-svn",
    ]
    .contains(&app)
    {
        return true;
    }
    for prefix in ["python-", "python3-"] {
        if let Some(rest) = app.strip_prefix(prefix) {
            let excluded = [
                "dev",
                "dbg",
                "minimal",
                "venv",
                "distutils",
                "lib2to3",
                "gdbm",
                "tk",
                "idle",
                "full",
                "all",
                "examples",
                "doc",
            ];
            if rest
                .chars()
                .next()
                .is_some_and(|character| character.is_ascii_lowercase())
                && !excluded.contains(&rest)
            {
                return true;
            }
        }
    }
    if app.starts_with("lib") && app.ends_with("-perl") && app.len() > "lib-perl".len() {
        return true;
    }
    if let Some(rest) = app.strip_prefix("ruby-") {
        if rest
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_lowercase())
            && !["dev", "full", "doc"].contains(&rest)
        {
            return true;
        }
    }
    if app.starts_with("node-")
        && app
            .strip_prefix("node-")
            .and_then(|rest| rest.chars().next())
            .is_some_and(|character| character.is_ascii_lowercase())
    {
        return true;
    }
    if app.starts_with("linux-headers") || app == "linux-libc-dev" {
        return true;
    }
    if app.starts_with("r-cran-") || app.starts_with("r-bioc-") || app.starts_with("elpa-") {
        return true;
    }
    if app.starts_with("lua-")
        && app
            .strip_prefix("lua-")
            .and_then(|rest| rest.chars().next())
            .is_some_and(|character| character.is_ascii_lowercase())
    {
        return true;
    }
    if app.starts_with("libghc-") && app.ends_with("-dev") && app.len() > "libghc--dev".len() {
        return true;
    }
    if let Some(rest) = app.strip_prefix("golang-") {
        if rest.ends_with("-dev") && !["golang-go", "golang-src", "golang-doc"].contains(&app) {
            return true;
        }
    }
    app.starts_with("texlive-") && !app.starts_with("texlive-bin")
}

fn is_cross_version_branch(app: &str, installed: &str, fixed_in: &str) -> bool {
    let installed = parse_distro_version(installed);
    let fixed = parse_distro_version(fixed_in);
    if installed.epoch != fixed.epoch {
        return false;
    }
    let installed_upstream = normalize_upstream(installed.upstream);
    let fixed_upstream = normalize_upstream(fixed.upstream);
    let installed_major = installed_upstream
        .split('.')
        .next()
        .and_then(parse_numeric_prefix);
    let fixed_major = fixed_upstream
        .split('.')
        .next()
        .and_then(parse_numeric_prefix);
    let (Some(installed_major), Some(fixed_major)) = (installed_major, fixed_major) else {
        return false;
    };
    if installed_major == fixed_major {
        return false;
    }
    contains_number_boundary(app, installed_major)
}

fn parse_numeric_prefix(value: &str) -> Option<u64> {
    let digits = value
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>();
    (!digits.is_empty()).then(|| digits.parse().unwrap_or(0))
}

fn contains_number_boundary(value: &str, number: u64) -> bool {
    let needle = number.to_string();
    value.match_indices(&needle).any(|(index, matched)| {
        let before_digit = value[..index]
            .chars()
            .next_back()
            .is_some_and(|character| character.is_ascii_digit());
        let after_digit = value[index + matched.len()..]
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_digit());
        !before_digit && !after_digit
    })
}

fn cve_year(cve_id: &str) -> Option<u64> {
    let start = cve_id.find("CVE-")? + 4;
    cve_id.get(start..start + 4)?.parse().ok()
}

fn current_year() -> u64 {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| (duration.as_secs() / 86_400) as i64)
        .unwrap_or(0);
    utc_year_from_unix_days(days)
}

fn utc_year_from_unix_days(days: i64) -> u64 {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    (year_of_era + era * 400 + (if month <= 2 { 1 } else { 0 })) as u64
}

fn deduplicate_cves(entries: Vec<KuduCveVulnerability>) -> Vec<KuduCveVulnerability> {
    let canonical = entries
        .iter()
        .filter(|entry| entry.cve_id.to_ascii_uppercase().starts_with("CVE-"))
        .map(|entry| pair_key(&entry.cve_id, &entry.app_name))
        .collect::<std::collections::HashSet<_>>();
    let all_pairs = entries
        .iter()
        .map(|entry| pair_key(&entry.cve_id, &entry.app_name))
        .collect::<std::collections::HashSet<_>>();
    entries
        .into_iter()
        .filter(|entry| {
            let pair = pair_key(&entry.cve_id, &entry.app_name);
            if !entry.cve_id.to_ascii_uppercase().starts_with("CVE-") && canonical.contains(&pair) {
                return false;
            }
            if let Some(base_name) = base_package_name(&entry.app_name) {
                return !all_pairs.contains(&pair_key(&entry.cve_id, base_name));
            }
            true
        })
        .collect()
}

fn pair_key(cve_id: &str, app_name: &str) -> String {
    format!(
        "{}|{}",
        normalize_cve_id(cve_id),
        app_name.to_ascii_lowercase()
    )
}

fn normalize_cve_id(cve_id: &str) -> &str {
    let bytes = cve_id.as_bytes();
    for start in 0..bytes.len().saturating_sub(5) {
        if bytes[start..].len() >= 6
            && bytes[start..start + 4].iter().all(u8::is_ascii_digit)
            && bytes[start + 4] == b'-'
            && bytes[start + 5..]
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count()
                > 0
        {
            let end = start
                + 5
                + bytes[start + 5..]
                    .iter()
                    .take_while(|byte| byte.is_ascii_digit())
                    .count();
            return &cve_id[start..end];
        }
    }
    cve_id
}

fn base_package_name(name: &str) -> Option<&str> {
    ["-dev", "-dbg", "-doc", "-udeb"]
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix))
}

#[cfg(test)]
mod tests {
    use super::{
        filter_false_positives, is_version_at_least, summarize, KuduCveSeverity,
        KuduCveVulnerability,
    };

    fn entry(
        cve_id: &str,
        app_name: &str,
        installed: &str,
        fixed: Option<&str>,
    ) -> KuduCveVulnerability {
        KuduCveVulnerability {
            id: 1,
            cve_id: cve_id.to_owned(),
            app_name: app_name.to_owned(),
            installed_version: installed.to_owned(),
            severity: KuduCveSeverity::High,
            cvss_score: None,
            fixed_in: fixed.map(str::to_owned),
            description: None,
            first_detected_at: String::new(),
            last_scanned_at: String::new(),
        }
    }

    #[test]
    fn distro_version_comparison_preserves_epoch_and_revision_rules() {
        assert!(is_version_at_least(
            "8:6.9.12.98+dfsg1-5.2build2",
            "7.0.1-7"
        ));
        assert!(is_version_at_least("2.39-0ubuntu8.7", "1.2.6-1"));
        assert!(!is_version_at_least("2.6.1-2ubuntu0.4", "2.6.3"));
        assert!(is_version_at_least("2.6.3-1", "2.6.3"));
        assert!(is_version_at_least(
            "2.9.14+dfsg-1.3ubuntu3.7",
            "2.12.7+dfsg+really2.9.14-0.4"
        ));
    }

    #[test]
    fn current_year_uses_utc_calendar_year() {
        assert_eq!(super::utc_year_from_unix_days(0), 1970);
        assert_eq!(super::utc_year_from_unix_days(20_454), 2026);
    }

    #[test]
    fn false_positive_filter_suppresses_misattributions_patched_rows_and_duplicates() {
        let rows = vec![
            entry(
                "DEBIAN-CVE-2014-6271",
                "bash-completion",
                "1.0",
                Some("2.0"),
            ),
            entry("CVE-2024-45492", "curl", "7.0", Some("9.0")),
            entry("DEBIAN-CVE-2024-45492", "curl", "7.0", Some("9.0")),
            entry("CVE-2024-45492", "curl-dev", "7.0", Some("9.0")),
        ];
        let result = filter_false_positives(rows);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].cve_id, "CVE-2024-45492");
        assert_eq!(summarize(&result).high, 1);
    }
}
