use crate::cancellation::CancellationToken;
use crate::error::AppError;
use std::collections::BTreeMap;
use std::net::IpAddr;

pub const MAX_SOURCE_BYTES: usize = 1_048_576;
pub const MAX_HOST_ENTRIES: usize = 5_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostsMapping {
    pub address: String,
    pub hostname: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostsConflict {
    pub hostname: String,
    pub existing_address: String,
    pub proposed_address: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostsUpdatePlan {
    pub result_text: String,
    pub applied: Vec<HostsMapping>,
    pub conflicts: Vec<HostsConflict>,
    pub replaced: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostsUpdatePreview {
    pub source_label: String,
    pub hosts_path: String,
    pub original_hash: String,
    pub result_hash: String,
    pub source_hash: String,
    pub source_entries: Vec<HostsMapping>,
    pub result_bytes: Vec<u8>,
    pub applied: Vec<HostsMapping>,
    pub conflicts: Vec<HostsConflict>,
    pub replaced: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostsUpdateStatus {
    Success,
    PartialSuccess,
}

impl HostsUpdateStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "Success",
            Self::PartialSuccess => "PartialSuccess",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostsUpdateOutcome {
    pub status: HostsUpdateStatus,
    pub message: String,
    pub backup_path: String,
    pub report_path: String,
    pub applied_count: usize,
    pub conflict_count: usize,
}

pub trait HostsUpdateProvider: Send + Sync {
    fn preview(
        &self,
        source_label: &str,
        source_url: &str,
        cancellation: &CancellationToken,
    ) -> Result<HostsUpdatePreview, AppError>;

    fn apply(
        &self,
        preview: &HostsUpdatePreview,
        cancellation: &CancellationToken,
    ) -> Result<HostsUpdateOutcome, AppError>;
}

pub fn parse_hosts_source(bytes: &[u8], text: &str) -> Result<Vec<HostsMapping>, AppError> {
    if bytes.len() > MAX_SOURCE_BYTES {
        return Err(AppError::new("Hosts 来源超过 1 MiB。"));
    }
    if text
        .chars()
        .any(|character| character.is_control() && !matches!(character, '\r' | '\n' | '\t'))
    {
        return Err(AppError::new("Hosts 来源包含控制字符。"));
    }
    let mut mappings = BTreeMap::<String, String>::new();
    for raw_line in text.trim_start_matches('\u{feff}').lines() {
        let line = raw_line
            .split_once('#')
            .map_or(raw_line, |(body, _)| body)
            .trim();
        if line.is_empty() {
            continue;
        }
        let mut tokens = line.split_whitespace();
        let raw_address = tokens
            .next()
            .ok_or_else(|| AppError::new(format!("Hosts 来源包含无效条目：{raw_line}")))?;
        if raw_address.contains('%') {
            return Err(AppError::new(format!(
                "Hosts 来源包含无效 IP：{raw_address}"
            )));
        }
        let address = raw_address
            .parse::<IpAddr>()
            .map_err(|_| AppError::new(format!("Hosts 来源包含无效 IP：{raw_address}")))?
            .to_string();
        let mut has_hostname = false;
        for raw_hostname in tokens {
            has_hostname = true;
            let hostname = normalize_hostname(raw_hostname)?;
            match mappings.get(&hostname) {
                Some(existing) if existing != &address => {
                    return Err(AppError::new(format!(
                        "Hosts 来源中域名 {hostname} 对应多个 IP。"
                    )));
                }
                Some(_) => continue,
                None => {
                    mappings.insert(hostname, address.clone());
                    if mappings.len() > MAX_HOST_ENTRIES {
                        return Err(AppError::new("Hosts 来源超过 5000 个域名条目。"));
                    }
                }
            }
        }
        if !has_hostname {
            return Err(AppError::new(format!("Hosts 来源包含无效条目：{raw_line}")));
        }
    }
    if mappings.is_empty() {
        return Err(AppError::new("Hosts 来源中没有有效映射。"));
    }
    Ok(mappings
        .into_iter()
        .map(|(hostname, address)| HostsMapping { address, hostname })
        .collect())
}

pub fn plan_hosts_update(
    existing_text: &str,
    entries: &[HostsMapping],
) -> Result<HostsUpdatePlan, AppError> {
    if entries.is_empty() || entries.len() > MAX_HOST_ENTRIES {
        return Err(AppError::new("Hosts 更新条目数量无效。"));
    }
    let (unmanaged_text, replaced) = remove_managed_blocks(existing_text)?;
    let mut existing = BTreeMap::<String, String>::new();
    for raw_line in unmanaged_text.lines() {
        let line = raw_line
            .split_once('#')
            .map_or(raw_line, |(body, _)| body)
            .trim();
        let mut tokens = line.split_whitespace();
        let Some(raw_address) = tokens.next() else {
            continue;
        };
        let Ok(address) = raw_address.parse::<IpAddr>() else {
            continue;
        };
        for raw_hostname in tokens {
            if let Ok(key) = normalize_hostname(raw_hostname) {
                existing.entry(key).or_insert_with(|| address.to_string());
            }
        }
    }

    let mut applied = Vec::new();
    let mut conflicts = Vec::new();
    for entry in entries {
        let hostname = normalize_hostname(&entry.hostname)?;
        let address = entry
            .address
            .parse::<IpAddr>()
            .map_err(|_| AppError::new(format!("Hosts 映射 IP 无效：{}", entry.address)))?
            .to_string();
        if let Some(existing_address) = existing.get(&hostname) {
            conflicts.push(HostsConflict {
                hostname,
                existing_address: existing_address.clone(),
                proposed_address: address,
            });
        } else {
            applied.push(HostsMapping { address, hostname });
        }
    }

    let newline = if unmanaged_text.contains("\r\n") {
        "\r\n"
    } else if unmanaged_text.contains('\n') {
        "\n"
    } else {
        "\r\n"
    };
    let mut result_text = unmanaged_text;
    if !applied.is_empty() {
        if !result_text.is_empty() && !result_text.ends_with(['\n', '\r']) {
            result_text.push_str(newline);
        }
        result_text.push_str("# AntiDefender Hosts begin");
        result_text.push_str(newline);
        for entry in &applied {
            result_text.push_str(&entry.address);
            result_text.push(' ');
            result_text.push_str(&entry.hostname);
            result_text.push_str(newline);
        }
        result_text.push_str("# AntiDefender Hosts end");
        result_text.push_str(newline);
    }
    Ok(HostsUpdatePlan {
        result_text,
        applied,
        conflicts,
        replaced,
    })
}

fn normalize_hostname(value: &str) -> Result<String, AppError> {
    let trimmed = value.trim().trim_end_matches('.');
    let ascii = idna::domain_to_ascii_strict(trimmed)
        .map_err(|_| AppError::new(format!("Hosts 来源包含无效域名：{value}")))?
        .to_ascii_lowercase();
    if ascii.is_empty()
        || ascii.len() > 253
        || ascii.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
    {
        return Err(AppError::new(format!("Hosts 来源包含无效域名：{value}")));
    }
    Ok(ascii)
}

fn remove_managed_blocks(text: &str) -> Result<(String, Vec<String>), AppError> {
    let mut output = String::with_capacity(text.len());
    let mut replaced = Vec::new();
    let mut state = None::<&str>;
    for full_line in split_lines_keep_endings(text) {
        let line = full_line.trim_end_matches(['\r', '\n']);
        let trimmed = line.trim();
        let begin = match trimmed {
            "# AntiDefender Hosts begin" => Some("AntiDefender"),
            "# fetch-github-hosts begin" => Some("Licoy"),
            _ => None,
        };
        let end = match trimmed {
            "# AntiDefender Hosts end" => Some("AntiDefender"),
            _ if trimmed.starts_with("# fetch-github-hosts end")
                && trimmed["# fetch-github-hosts end".len()..]
                    .chars()
                    .next()
                    .map_or(true, char::is_whitespace) =>
            {
                Some("Licoy")
            }
            _ => None,
        };
        if let Some(begin) = begin {
            if state.is_some() {
                return Err(AppError::new("Hosts 管理标记存在嵌套，已停止更新。"));
            }
            state = Some(begin);
            continue;
        }
        if let Some(end) = end {
            if state != Some(end) {
                return Err(AppError::new("Hosts 管理标记起止不配对，已停止更新。"));
            }
            state = None;
            continue;
        }
        if state.is_none() {
            output.push_str(full_line);
        } else if !trimmed.is_empty() && !trimmed.starts_with('#') {
            replaced.push(trimmed.to_owned());
        }
    }
    if state.is_some() {
        return Err(AppError::new("Hosts 管理标记缺少结束行，已停止更新。"));
    }
    Ok((output, replaced))
}

fn split_lines_keep_endings(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0;
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\r' || bytes[index] == b'\n' {
            let end = if bytes[index] == b'\r' && bytes.get(index + 1) == Some(&b'\n') {
                index + 2
            } else {
                index + 1
            };
            lines.push(&text[start..end]);
            start = end;
            index = end;
        } else {
            index += 1;
        }
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::{parse_hosts_source, plan_hosts_update, HostsMapping};

    #[test]
    fn parses_and_normalizes_hosts_mappings_and_deduplicates_same_address() {
        let bytes = b"127.0.0.2 Example.com alias.example.com\n127.0.0.2 EXAMPLE.COM # duplicate\n";
        let source = std::str::from_utf8(bytes).unwrap();
        assert_eq!(
            parse_hosts_source(bytes, source).unwrap(),
            [
                HostsMapping {
                    address: "127.0.0.2".to_owned(),
                    hostname: "alias.example.com".to_owned(),
                },
                HostsMapping {
                    address: "127.0.0.2".to_owned(),
                    hostname: "example.com".to_owned(),
                }
            ]
        );
    }

    #[test]
    fn accepts_idn_and_rejects_invalid_ip_conflicts_and_empty_sources() {
        let source = "2001:db8::1 例子.测试";
        let entries = parse_hosts_source(source.as_bytes(), source).unwrap();
        assert_eq!(entries[0].hostname, "xn--fsqu00a.xn--0zwm56d");
        assert!(parse_hosts_source(
            b"127.0.0.1 example.com\n::1 example.com",
            "127.0.0.1 example.com\n::1 example.com"
        )
        .is_err());
        assert!(parse_hosts_source(b"%bad example.com", "%bad example.com").is_err());
        assert!(parse_hosts_source(b"# only comment", "# only comment").is_err());
        let with_bom = "\u{feff}192.0.2.1 example.com\n";
        assert_eq!(
            parse_hosts_source(with_bom.as_bytes(), with_bom)
                .unwrap()
                .len(),
            1
        );
        assert!(parse_hosts_source(&vec![b'a'; super::MAX_SOURCE_BYTES + 1], "x").is_err());
    }

    #[test]
    fn plans_conflicts_and_replaces_both_supported_managed_blocks() {
        let current = "127.0.0.1 localhost\r\n# AntiDefender Hosts begin\r\n192.0.2.3 old.example\r\n# AntiDefender Hosts end\r\n# fetch-github-hosts begin\r\n192.0.2.4 licoy.example\r\n# fetch-github-hosts end\r\n";
        let plan = plan_hosts_update(
            current,
            &[
                HostsMapping {
                    address: "127.0.0.1".to_owned(),
                    hostname: "localhost".to_owned(),
                },
                HostsMapping {
                    address: "203.0.113.8".to_owned(),
                    hostname: "new.example".to_owned(),
                },
            ],
        )
        .unwrap();
        assert_eq!(plan.conflicts.len(), 1);
        assert_eq!(plan.applied.len(), 1);
        assert_eq!(
            plan.replaced,
            ["192.0.2.3 old.example", "192.0.2.4 licoy.example"]
        );
        assert!(plan.result_text.contains("203.0.113.8 new.example\r\n"));
        assert!(!plan.result_text.contains("old.example"));
        assert!(!plan.result_text.contains("licoy.example"));
    }

    #[test]
    fn refuses_nested_unpaired_or_unclosed_managed_blocks() {
        for text in [
            "# AntiDefender Hosts begin\n# fetch-github-hosts begin\n# fetch-github-hosts end\n# AntiDefender Hosts end\n",
            "# AntiDefender Hosts end\n",
            "# AntiDefender Hosts begin\n192.0.2.1 evil.test\n",
        ] {
            assert!(
                plan_hosts_update(
                    text,
                    &[HostsMapping {
                        address: "192.0.2.1".to_owned(),
                        hostname: "good.test".to_owned()
                    }]
                )
                .is_err()
            );
        }
    }

    #[test]
    fn removes_managed_block_without_leaving_an_extra_line_ending() {
        let plan = plan_hosts_update(
            "# AntiDefender Hosts begin\r\n192.0.2.1 old.example\r\n# AntiDefender Hosts end\r\n127.0.0.1 localhost\r\n",
            &[HostsMapping { address: "192.0.2.2".to_owned(), hostname: "new.example".to_owned() }],
        ).unwrap();
        assert!(plan
            .result_text
            .starts_with("127.0.0.1 localhost\r\n# AntiDefender Hosts begin\r\n"));
        assert!(!plan.result_text.starts_with("\r\n"));
    }
}
