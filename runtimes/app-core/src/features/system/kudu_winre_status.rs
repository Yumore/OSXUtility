use serde::Serialize;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum KuduWinReStatus {
    Enabled,
    Disabled,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduWinReInfo {
    pub status: KuduWinReStatus,
    pub location: Option<String>,
    pub bcd_identifier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub trait KuduWinReStatusProvider: Send + Sync {
    fn get_status(&self) -> Result<KuduWinReInfo, KuduWinReStatusError>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum KuduWinReStatusError {
    UnsupportedPlatform,
    PermissionDenied,
    Failed(String),
}

pub fn parse_winre_info(stdout: &str, failure_detail: Option<&str>) -> KuduWinReInfo {
    let status = parse_status(stdout);
    let location = stdout.lines().find_map(|line| {
        let (label, value) = line.split_once(':')?;
        label
            .trim()
            .eq_ignore_ascii_case("Windows RE location")
            .then(|| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    });
    let bcd_identifier = stdout.lines().find_map(|line| {
        let (label, value) = line.split_once(':')?;
        if !label
            .trim()
            .eq_ignore_ascii_case("Boot Configuration Data (BCD) identifier")
        {
            return None;
        }
        let identifier = value.trim();
        (identifier.len() == 36
            && identifier
                .chars()
                .all(|character| character.is_ascii_hexdigit() || character == '-'))
        .then(|| identifier.to_owned())
    });
    let error = (status == KuduWinReStatus::Unknown).then(|| {
        failure_detail
            .map(str::trim)
            .filter(|detail| !detail.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                "reagentc /info did not report a recognisable status (needs an elevated shell)"
                    .to_owned()
            })
    });
    KuduWinReInfo {
        status,
        location,
        bcd_identifier,
        error,
    }
}

fn parse_status(stdout: &str) -> KuduWinReStatus {
    for line in stdout.lines() {
        let Some((_, value)) = line.rsplit_once(':') else {
            continue;
        };
        if let Some(status) = parse_status_token(value) {
            return status;
        }
    }
    KuduWinReStatus::Unknown
}

fn parse_status_token(value: &str) -> Option<KuduWinReStatus> {
    match value.trim().to_lowercase().as_str() {
        "enabled" | "включено" => Some(KuduWinReStatus::Enabled),
        "disabled" | "отключено" => Some(KuduWinReStatus::Disabled),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_winre_info, KuduWinReStatus};

    #[test]
    fn parses_english_status_location_and_valid_bcd_identifier() {
        let info = parse_winre_info(
            "Windows RE status: Enabled\r\nWindows RE location: \\\\?\\GLOBALROOT\\device\\harddisk0\\partition4\\Recovery\\WindowsRE\r\nBoot Configuration Data (BCD) identifier: 12345678-1234-abcd-9876-1234567890ab",
            None,
        );
        assert_eq!(info.status, KuduWinReStatus::Enabled);
        assert_eq!(
            info.location.as_deref(),
            Some(r"\\?\GLOBALROOT\device\harddisk0\partition4\Recovery\WindowsRE")
        );
        assert_eq!(
            info.bcd_identifier.as_deref(),
            Some("12345678-1234-abcd-9876-1234567890ab")
        );
        assert_eq!(info.error, None);
    }

    #[test]
    fn recognizes_supported_localized_status_tokens() {
        assert_eq!(
            parse_winre_info("Состояние Windows RE: Включено", None).status,
            KuduWinReStatus::Enabled
        );
        assert_eq!(
            parse_winre_info("Состояние Windows RE: Отключено", None).status,
            KuduWinReStatus::Disabled
        );
    }

    #[test]
    fn unknown_status_preserves_command_failure_detail_without_guessing() {
        let info = parse_winre_info("Windows RE location: ", Some("access denied"));
        assert_eq!(info.status, KuduWinReStatus::Unknown);
        assert_eq!(info.location, None);
        assert_eq!(info.error.as_deref(), Some("access denied"));
    }

    #[test]
    fn malformed_bcd_identifiers_are_omitted() {
        let info = parse_winre_info(
            "Windows RE status: Disabled\nBoot Configuration Data (BCD) identifier: invalid",
            None,
        );
        assert_eq!(info.status, KuduWinReStatus::Disabled);
        assert_eq!(info.bcd_identifier, None);
    }
}
