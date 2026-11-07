use app_core::kudu_cloud::validated_saved_cloud_api_key;
use app_core::kudu_cve_scanner::{
    filter_false_positives, summarize, KuduCvePageResult, KuduCveQuery, KuduCveScannerProvider,
    KuduCveSummary, KuduCveVulnerability,
};
use app_platform_windows::{WindowsKuduCveScanner, WindowsKuduSettingsStore};
use serde_json::{json, Value};

const USAGE: &str = "kudu --cli cve <list>";
const MAX_CVE_PAGES: usize = 1_000;
const MAX_CVE_RESULT_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct CveCliOptions {
    json: bool,
    quiet: bool,
    verbose: bool,
    help: bool,
    version: bool,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let options = match parse_options(args) {
        Ok(options) => options,
        Err(()) => return Err(report_usage(args)),
    };
    if options.help {
        println!("Usage: {USAGE}");
        return Ok(());
    }
    if options.version {
        println!("Kudu v{}", crate::KUDU_CLI_VERSION);
        return Ok(());
    }
    if args
        .iter()
        .any(|argument| argument != "list" && !is_option(argument))
        || !args.iter().any(|argument| argument == "list")
    {
        return Err(report_usage(args));
    }

    let settings = WindowsKuduSettingsStore;
    let credentials = settings.read_cloud_credentials_readonly().map_err(|_| {
        report_error(
            &options,
            1,
            "Cloud agent failed to connect",
            "Cloud agent failed to connect. Check your API key and network.",
        )
    })?;
    match validated_saved_cloud_api_key(&credentials) {
        Ok(Some(_)) => {}
        Ok(None) => {
            return Err(report_error(
                &options,
                1,
                "No cloud API key configured",
                "No cloud API key configured. Link via Settings → Cloud.",
            ));
        }
        Err(_) => {
            return Err(report_error(
                &options,
                1,
                "Cloud agent failed to connect",
                "Cloud agent failed to connect. Check your API key and network.",
            ));
        }
    }
    if credentials.machine_id.is_empty() {
        let error = "No existing Kudu Cloud device ID. Link via Settings → Cloud before scanning.";
        return Err(report_error(&options, 1, error, error));
    }
    cli_log(&options, "Connecting to cloud...");
    let scanner = WindowsKuduCveScanner::from_saved_credentials(credentials).map_err(|_| {
        report_error(
            &options,
            1,
            "Cloud agent failed to connect",
            "Cloud agent failed to connect. Check your API key and network.",
        )
    })?;

    cli_log(&options, "Fetching vulnerabilities...");
    let first_page = match scanner.fetch(&query(1)) {
        Ok(page) => page,
        Err(error) => {
            return Err(report_error(
                &options,
                1,
                &error,
                &format!("Failed: {error}"),
            ))
        }
    };

    if options.json {
        let all_pages = match fetch_all_pages(&scanner, first_page) {
            Ok(result) => result,
            Err(error) => return Err(report_error(&options, 1, &error, &error)),
        };
        print_json(&result_json(&all_pages));
        if has_threats(&all_pages.summary) {
            return Err((7, String::new()));
        }
    } else {
        print_text_page(&options, &first_page);
        if has_threats(&first_page.summary) {
            return Err((7, String::new()));
        }
    }
    Ok(())
}

fn parse_options(args: &[String]) -> Result<CveCliOptions, ()> {
    let mut options = CveCliOptions {
        json: false,
        quiet: false,
        verbose: false,
        help: false,
        version: false,
    };
    for argument in args {
        match argument.as_str() {
            "list" => {}
            "--json" => options.json = true,
            "--quiet" | "-q" => options.quiet = true,
            "--verbose" => options.verbose = true,
            "--help" | "-h" => options.help = true,
            "--version" | "-v" => options.version = true,
            _ => return Err(()),
        }
    }
    if options.quiet && options.verbose {
        return Err(());
    }
    Ok(options)
}

fn fetch_all_pages(
    provider: &dyn KuduCveScannerProvider,
    first_page: KuduCvePageResult,
) -> Result<KuduCvePageResult, String> {
    let library_size = first_page.library_size;
    let mut estimated_bytes = 0usize;
    let mut entries = Vec::with_capacity(first_page.vulnerabilities.len());
    append_page_entries(
        &mut entries,
        &mut estimated_bytes,
        first_page.vulnerabilities,
    )?;
    let mut page_number = 1;
    let mut has_next_page = first_page.has_next_page;
    while has_next_page {
        if page_number >= MAX_CVE_PAGES {
            return Err(format!(
                "CVE results exceed the {MAX_CVE_PAGES}-page safety limit; no partial JSON was returned."
            ));
        }
        page_number += 1;
        let page = provider.fetch(&query(page_number))?;
        append_page_entries(&mut entries, &mut estimated_bytes, page.vulnerabilities)?;
        has_next_page = page.has_next_page;
    }
    let vulnerabilities = filter_false_positives(entries);
    let summary = summarize(&vulnerabilities);
    let total = vulnerabilities.len();
    Ok(KuduCvePageResult {
        vulnerabilities,
        summary,
        total,
        has_next_page: false,
        library_size,
    })
}

fn append_page_entries(
    entries: &mut Vec<KuduCveVulnerability>,
    estimated_bytes: &mut usize,
    page_entries: Vec<KuduCveVulnerability>,
) -> Result<(), String> {
    for entry in page_entries {
        let row_size = std::mem::size_of::<KuduCveVulnerability>()
            .saturating_add(entry.cve_id.len())
            .saturating_add(entry.app_name.len())
            .saturating_add(entry.installed_version.len())
            .saturating_add(entry.fixed_in.as_ref().map_or(0, String::len))
            .saturating_add(entry.description.as_ref().map_or(0, String::len))
            .saturating_add(entry.first_detected_at.len())
            .saturating_add(entry.last_scanned_at.len());
        *estimated_bytes = estimated_bytes.saturating_add(row_size);
        if *estimated_bytes > MAX_CVE_RESULT_BYTES {
            return Err(format!(
                "CVE results exceed the {} MiB safety limit; no partial JSON was returned.",
                MAX_CVE_RESULT_BYTES / (1024 * 1024)
            ));
        }
        entries.push(entry);
    }
    Ok(())
}

fn query(page: usize) -> KuduCveQuery {
    KuduCveQuery {
        page,
        severity: "all".to_owned(),
        search: String::new(),
    }
}

fn print_text_page(options: &CveCliOptions, page: &KuduCvePageResult) {
    if options.quiet {
        return;
    }
    let summary = page.summary;
    cli_log(
        options,
        &format!(
            "  This page: {}  Critical: {}  High: {}  Medium: {}  Low: {}",
            page.vulnerabilities.len(),
            summary.critical,
            summary.high,
            summary.medium,
            summary.low
        ),
    );
    if page.vulnerabilities.is_empty() {
        cli_log(options, "  No vulnerabilities found.");
        return;
    }
    for vulnerability in &page.vulnerabilities {
        let fix = vulnerability
            .fixed_in
            .as_deref()
            .map(|version| format!(" → fix: {version}"))
            .unwrap_or_default();
        let cvss = vulnerability
            .cvss_score
            .map(|score| format!(" (CVSS {score})"))
            .unwrap_or_default();
        cli_log(
            options,
            &format!(
                "  [{:8}] {} {} — {}{}{}",
                vulnerability.severity.as_str().to_uppercase(),
                vulnerability.app_name,
                vulnerability.installed_version,
                vulnerability.cve_id,
                cvss,
                fix
            ),
        );
    }
    if page.has_next_page {
        cli_log(
            options,
            "  More pages are available. Use --json to retrieve all results.",
        );
    }
}

fn result_json(page: &KuduCvePageResult) -> Value {
    json!({
        "vulnerabilities": page.vulnerabilities.iter().map(vulnerability_json).collect::<Vec<_>>(),
        "summary": summary_json(page.summary),
        "total": page.total,
        "librarySize": page.library_size,
    })
}

fn vulnerability_json(vulnerability: &KuduCveVulnerability) -> Value {
    json!({
        "id": vulnerability.id,
        "cveId": vulnerability.cve_id,
        "appName": vulnerability.app_name,
        "installedVersion": vulnerability.installed_version,
        "severity": vulnerability.severity.as_str(),
        "cvssScore": vulnerability.cvss_score,
        "fixedIn": vulnerability.fixed_in,
        "description": vulnerability.description,
        "firstDetectedAt": vulnerability.first_detected_at,
        "lastScannedAt": vulnerability.last_scanned_at,
    })
}

fn summary_json(summary: KuduCveSummary) -> Value {
    json!({
        "critical": summary.critical,
        "high": summary.high,
        "medium": summary.medium,
        "low": summary.low,
    })
}

fn has_threats(summary: &KuduCveSummary) -> bool {
    summary.critical > 0 || summary.high > 0
}

fn report_usage(args: &[String]) -> (u8, String) {
    if args.iter().any(|argument| argument == "--json") {
        print_json(&json!({ "error": "invalid_usage", "usage": USAGE }));
        (2, String::new())
    } else {
        println!("Usage: {USAGE}");
        (2, String::new())
    }
}

fn report_error(
    options: &CveCliOptions,
    code: u8,
    json_message: &str,
    text_message: &str,
) -> (u8, String) {
    if options.json {
        print_json(&json!({ "error": json_message }));
        (code, String::new())
    } else if options.quiet {
        (code, String::new())
    } else {
        println!("{text_message}");
        (code, String::new())
    }
}

fn print_json(value: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).expect("JSON serialization")
    );
}

fn cli_log(options: &CveCliOptions, message: &str) {
    if options.quiet {
        return;
    }
    if options.json {
        eprintln!("{message}");
    } else {
        println!("{message}");
    }
}

fn is_option(argument: &str) -> bool {
    matches!(
        argument,
        "--json" | "--quiet" | "-q" | "--verbose" | "--help" | "-h" | "--version" | "-v"
    )
}
