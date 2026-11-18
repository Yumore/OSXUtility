use regex::{Regex, RegexSet};
use std::path::Path;
use std::sync::OnceLock;

const SCRIPT_INDICATOR_PATTERNS: &[&str] = &[
    r"(?i)-e(nc(odedcommand)?)?[\s]+[A-Za-z0-9+/=]{40,}",
    r"(?i)\b(invoke-webrequest|iwr|wget|curl|net\.webclient|downloadstring|downloadfile|start-bitstransfer)\b",
    r"(?i)\b(invoke-expression|iex|start-process|invoke-command)\b",
    r"(?i)amsiutils|amsiinitfailed|amsi\.dll",
    r"(?i)\[ref\]|\[runtime",
    r"(?i)\[system\.reflection\.assembly\]::load",
    r"(?i)\[convert\]::frombase64string",
    r"(?i)sekurlsa|mimikatz|invoke-mimikatz|get-credential.*dump",
    r"(?i)certutil\s+.*-decode",
    r"(?i)certutil\s+.*-urlcache\s+.*-split\s+.*-f\s+",
    r"(?i)bitsadmin\s+.*/transfer\s+.*http",
    r"(?i)mshta\s+(vbscript|javascript|http)",
    r"(?i)reg\s+add\s+.*\\run\s",
    r"(?i)http|%temp%|%appdata%",
    r"(?i)wscript\.shell|shell\.application",
    r"(?i)msxml2\.xmlhttp|winhttp|internetexplorer\.application|microsoft\.xmlhttp",
    r"(?i)scripting\.filesystemobject.*createtextfile|adodb\.stream.*savetofile",
    r"(?i)\.exe|\.dll|\.bat|\.cmd|\.ps1",
    r"(?i)\bchr\s*\(",
    r"(?i)String\.fromCharCode",
    r"(?i)<script",
    r"(?i)msxml2|xmlhttp|http",
    r"(?i)\.run|\.exec|\.shellexecute",
    r"(?i)TVqQAAMAAAAEAAAA|TVpQAAIAAAAEAA",
];

/// Return the normalized script extension handled by Kudu's content heuristics.
pub fn script_extension(path: &Path) -> Option<&'static str> {
    match path
        .extension()?
        .to_string_lossy()
        .to_ascii_lowercase()
        .as_str()
    {
        "ps1" => Some(".ps1"),
        "bat" => Some(".bat"),
        "cmd" => Some(".cmd"),
        "vbs" => Some(".vbs"),
        "vbe" => Some(".vbe"),
        "wsh" => Some(".wsh"),
        "wsf" => Some(".wsf"),
        "js" => Some(".js"),
        "jse" => Some(".jse"),
        "hta" => Some(".hta"),
        _ => None,
    }
}

/// Identify strong script indicators shared by the Windows and POSIX scanners.
/// A report requires at least two indicators, except an embedded base64 PE.
pub fn analyze_script_content(content: &str, extension: &str) -> Option<Vec<&'static str>> {
    let matched = script_indicator_patterns().matches(content);
    let mut indicators = Vec::new();
    let has = |index: usize| matched.matched(index);
    match extension {
        ".ps1" => {
            if has(0) {
                indicators.push("encoded PowerShell command");
            }
            if has(1) && has(2) {
                indicators.push("download-and-execute pattern");
            }
            if has(3) && has(4) {
                indicators.push("AMSI bypass attempt");
            }
            if has(5) && has(6) {
                indicators.push("reflective assembly loading from base64");
            }
            if has(7) {
                indicators.push("credential dumping tool reference");
            }
        }
        ".bat" | ".cmd" => {
            if has(8) || has(9) {
                indicators.push("certutil abuse (decode/download)");
            }
            if has(10) {
                indicators.push("bitsadmin download");
            }
            if has(11) {
                indicators.push("mshta script execution");
            }
            if has(12) && has(13) {
                indicators.push("registry persistence to temp/remote path");
            }
        }
        ".vbs" | ".vbe" | ".wsh" | ".wsf" | ".js" | ".jse" => {
            if has(14) && has(15) {
                indicators.push("shell execution with network access");
            }
            if has(14) && has(16) && has(17) {
                indicators.push("drops executable to disk");
            }
            let chr_count = script_chr_counter().find_iter(content).take(21).count();
            let from_char_count = script_from_char_code_counter()
                .find_iter(content)
                .take(21)
                .count();
            if chr_count > 20 || from_char_count > 20 {
                indicators.push("heavy character-code obfuscation");
            }
        }
        ".hta" => {
            if has(14) && has(20) && has(21) && has(22) {
                indicators.push("HTA with download and execution");
            }
        }
        _ => return None,
    }
    let has_embedded_pe = has(23);
    if has_embedded_pe {
        indicators.push("base64-encoded executable embedded in script");
    }
    if indicators.len() >= 2 || has_embedded_pe {
        Some(indicators)
    } else {
        None
    }
}

fn script_indicator_patterns() -> &'static RegexSet {
    static PATTERNS: OnceLock<RegexSet> = OnceLock::new();
    PATTERNS
        .get_or_init(|| RegexSet::new(SCRIPT_INDICATOR_PATTERNS).expect("static script patterns"))
}

fn script_chr_counter() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"(?i)\bchr\s*\(").expect("static Chr pattern"))
}

fn script_from_char_code_counter() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"(?i)String\.fromCharCode").expect("static fromCharCode pattern")
    })
}
