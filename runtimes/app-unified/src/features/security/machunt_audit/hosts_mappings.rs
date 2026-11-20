use super::{limited_text, CheckOutcome, CheckStatus, Finding, Report, MAX_FINDINGS};
use std::fs::File;
use std::io::Read;
use std::path::Path;

const HOSTS_PATH: &str = "/etc/hosts";
const MAX_HOSTS_BYTES: u64 = 1024 * 1024;

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let file = match File::open(HOSTS_PATH) {
        Ok(file) => file,
        Err(_) => {
            report.notes.push(
                "The Rust hosts-file query could not open /etc/hosts; mappings could not be checked."
                    .to_owned(),
            );
            push_status(&mut report, CheckOutcome::Incomplete);
            return report;
        }
    };
    let mut bytes = Vec::new();
    let read_result = file.take(MAX_HOSTS_BYTES + 1).read_to_end(&mut bytes);
    if read_result.is_err() {
        report.notes.push(
            "The Rust hosts-file query could not read the complete file; mappings may be incomplete."
                .to_owned(),
        );
        report.truncated = true;
    }
    if bytes.len() as u64 > MAX_HOSTS_BYTES {
        bytes.truncate(MAX_HOSTS_BYTES as usize);
        report.notes.push(
            "The Rust hosts-file query reached its 1 MiB safety limit; mappings may be incomplete."
                .to_owned(),
        );
        report.truncated = true;
    }

    if std::str::from_utf8(&bytes).is_err() {
        report.notes.push(
            "The Rust hosts-file query returned non-UTF-8 data; mappings may be incomplete."
                .to_owned(),
        );
        report.truncated = true;
    }

    let contents = String::from_utf8_lossy(&bytes);
    let mut in_managed_block = false;
    for source_line in contents.lines() {
        let line = source_line.strip_suffix('\r').unwrap_or(source_line);
        if line == "# fetch-github-hosts begin" {
            in_managed_block = true;
            continue;
        }
        if line == "# fetch-github-hosts end" {
            in_managed_block = false;
            continue;
        }
        if in_managed_block {
            continue;
        }

        let entry = line.split('#').next().unwrap_or_default();
        let mut fields = entry.split_whitespace();
        let Some(ip) = fields.next() else {
            continue;
        };
        let hosts = fields.collect::<Vec<_>>();
        if hosts.is_empty() || is_default_mapping(ip, &hosts) {
            continue;
        }
        push_finding(&mut report, entry);
    }
    let outcome = if report.truncated {
        CheckOutcome::Incomplete
    } else if !report.findings.is_empty() {
        CheckOutcome::Finding
    } else {
        CheckOutcome::Clear
    };
    push_status(&mut report, outcome);
    report
}

fn push_status(report: &mut Report, outcome: CheckOutcome) {
    let summary = match outcome {
        CheckOutcome::Clear => "No non-default Hosts mappings were found.",
        CheckOutcome::Finding => "Custom Hosts mappings were found; review the listed entries.",
        CheckOutcome::Incomplete => {
            "Hosts-file coverage is incomplete; see scan notes and retained mappings."
        }
    };
    report.check_statuses.push(CheckStatus {
        section: "Network Settings",
        check: "Hosts-file mappings",
        outcome,
        summary,
    });
}

fn is_default_mapping(ip: &str, hosts: &[&str]) -> bool {
    if ip == "255.255.255.255" {
        hosts
            .iter()
            .all(|host| host.eq_ignore_ascii_case("broadcasthost"))
    } else if matches!(ip, "127.0.0.1" | "::1" | "fe80::1%lo0") {
        hosts.iter().all(|host| {
            host.eq_ignore_ascii_case("localhost")
                || host.eq_ignore_ascii_case("localhost.localdomain")
        })
    } else {
        false
    }
}

fn push_finding(report: &mut Report, entry: &str) {
    report.score_penalty = report.score_penalty.saturating_add(4);
    if report.findings.len() >= MAX_FINDINGS {
        report.other_findings = report.other_findings.saturating_add(1);
        report.truncated = true;
        return;
    }
    report.findings.push(Finding {
        category: "Hosts",
        severity: "warning",
        title: "Custom Hosts mapping".to_owned(),
        detail: limited_text(&safe_text(&format!("Custom hosts mapping: {entry}")), 512),
        path: Some(Path::new(HOSTS_PATH).display().to_string()),
    });
}

fn safe_text(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect()
}
