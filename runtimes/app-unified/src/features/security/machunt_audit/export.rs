use super::{Finding, Report};

const MAX_REPORT_BYTES: usize = 2 * 1024 * 1024;

pub fn text(report: &Report) -> Result<String, String> {
    let mut output = String::new();
    output.push_str("Machunt macOS read-only security audit\n");
    if let Some(score) = report.score {
        output.push_str(&format!(
            "Score: {score}/100 ({})\n",
            report.grade.as_deref().unwrap_or("unknown")
        ));
    }
    output.push_str(&format!("Mapped findings: {}\n", report.findings.len()));
    output.push_str(&format!(
        "Other findings not shown: {}\n",
        report.other_findings
    ));
    if report.deep_log_requested {
        output.push_str(&format!(
            "Deep unified-log triage: requested ({})\n",
            if report.deep_log_incomplete {
                "incomplete"
            } else {
                "completed"
            }
        ));
    }
    if report.truncated {
        output.push_str(
            "Note: Some checks may be incomplete or the finding display limit may have been reached.\n",
        );
    }
    output.push('\n');
    for note in &report.notes {
        output.push_str("Note: ");
        output.push_str(note);
        output.push('\n');
    }
    if report.findings.is_empty() {
        output.push_str("No mapped findings were recorded.\n");
    } else {
        output.push_str("Findings\n--------\n");
        for finding in &report.findings {
            write_finding_text(&mut output, finding);
        }
    }
    ensure_bounded(output)
}

pub fn json(report: &Report) -> Result<String, String> {
    let value = serde_json::json!({
        "tool": "machunt",
        "schema_version": 1,
        "platform": "macOS",
        "read_only": true,
        "score": report.score,
        "grade": report.grade,
        "mapped_findings": report.findings.len(),
        "other_findings": report.other_findings,
        "truncated": report.truncated,
        "deep_log_requested": report.deep_log_requested,
        "deep_log_incomplete": report.deep_log_incomplete,
        "notes": report.notes,
        "findings": report.findings.iter().map(|finding| {
            serde_json::json!({
                "severity": finding.severity,
                "category": finding.category,
                "title": finding.title,
                "detail": finding.detail,
                "path": finding.path,
            })
        }).collect::<Vec<_>>(),
    });
    let output = serde_json::to_string_pretty(&value)
        .map_err(|_| "Machunt JSON report could not be encoded.".to_owned())?;
    ensure_bounded(output)
}

pub fn html(report: &Report) -> Result<String, String> {
    let score = report
        .score
        .map(|value| value.to_string())
        .unwrap_or_else(|| "—".to_owned());
    let grade = report.grade.as_deref().unwrap_or("—");
    let mut output = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Machunt report</title><style>{STYLE}</style></head><body><main><header><div><p class=\"brand\">MACHUNT · macOS SECURITY AUDIT</p><h1>Read-only audit report</h1><p class=\"muted\">Generated from the current in-app report. No system changes were made.</p></div><div class=\"score\"><strong>{}</strong><span>GRADE {}</span></div></header><section class=\"summary\"><span>{} mapped findings</span><span>{} other findings not shown</span></section>",
        escape_html(&score),
        escape_html(grade),
        report.findings.len(),
        report.other_findings,
    );
    if report.truncated {
        output.push_str("<p class=\"notice\">Some checks may be incomplete or the finding display limit may have been reached; review the scan notes below.</p>");
    }
    if report.deep_log_requested {
        output.push_str(if report.deep_log_incomplete {
            "<p class=\"notice\">Deep unified-log triage was requested but did not complete.</p>"
        } else {
            "<p class=\"notice\">Deep unified-log triage completed.</p>"
        });
    }
    if !report.notes.is_empty() {
        output.push_str("<section class=\"card\"><h2>Notes</h2><ul>");
        for note in &report.notes {
            output.push_str("<li>");
            output.push_str(&escape_html(note));
            output.push_str("</li>");
        }
        output.push_str("</ul></section>");
    }
    if report.findings.is_empty() {
        output.push_str("<section class=\"empty\">No mapped findings were recorded.</section>");
    } else {
        output.push_str("<section class=\"card\"><h2>Findings</h2><ul class=\"findings\">");
        for finding in &report.findings {
            write_finding_html(&mut output, finding);
        }
        output.push_str("</ul></section>");
    }
    output.push_str("<footer>A finding is a review signal, not proof of compromise. This report contains only data present in the current Machunt panel.</footer></main></body></html>");
    ensure_bounded(output)
}

fn write_finding_text(output: &mut String, finding: &Finding) {
    output.push_str(&format!(
        "[{}] {} · {}\n  {}\n",
        finding.severity.to_ascii_uppercase(),
        finding.category,
        finding.title,
        finding.detail
    ));
    if let Some(path) = &finding.path {
        output.push_str("  Path: ");
        output.push_str(path);
        output.push('\n');
    }
}

fn write_finding_html(output: &mut String, finding: &Finding) {
    let severity_class = match finding.severity {
        "critical" => "critical",
        "high" => "high",
        "warning" => "warning",
        _ => "info",
    };
    output.push_str(&format!(
        "<li class=\"finding {severity_class}\"><span class=\"tag\">{}</span><h3>{} · {}</h3><p>{}</p>",
        escape_html(&finding.severity.to_ascii_uppercase()),
        escape_html(finding.category),
        escape_html(&finding.title),
        escape_html(&finding.detail),
    ));
    if let Some(path) = &finding.path {
        output.push_str("<code>");
        output.push_str(&escape_html(path));
        output.push_str("</code>");
    }
    output.push_str("</li>");
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn ensure_bounded(output: String) -> Result<String, String> {
    if output.len() > MAX_REPORT_BYTES {
        Err("Machunt report exceeds the 2 MiB export limit.".to_owned())
    } else {
        Ok(output)
    }
}

const STYLE: &str = r#"
:root{color-scheme:dark;--bg:#0b0f17;--panel:#131a26;--line:#263244;--text:#e5e7eb;--muted:#94a3b8;--accent:#a78bfa;--red:#f87171;--orange:#fb923c;--yellow:#facc15;--blue:#7dd3fc}
*{box-sizing:border-box}body{margin:0;background:radial-gradient(1000px 500px at 10% -10%,#1b2942,var(--bg) 65%);color:var(--text);font:15px/1.6 -apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif}.wrap{max-width:960px;margin:auto;padding:32px 20px 64px}main{max-width:960px;margin:auto;padding:32px 20px 64px}header{display:flex;justify-content:space-between;align-items:center;gap:24px;border:1px solid var(--line);border-radius:18px;background:var(--panel);padding:24px;margin-bottom:20px}.brand{color:var(--accent);font-size:12px;font-weight:800;letter-spacing:.12em}h1{font-size:25px;margin:.2em 0}.muted,footer{color:var(--muted)}.score{display:grid;place-content:center;text-align:center;width:112px;height:112px;border-radius:50%;background:#202a3b;border:8px solid var(--accent);flex:none}.score strong{font-size:32px}.score span{font-size:10px;letter-spacing:.1em;color:var(--muted)}.summary{display:flex;flex-wrap:wrap;gap:10px;margin:18px 0}.summary span,.card,.notice,.empty{border:1px solid var(--line);border-radius:14px;background:var(--panel)}.summary span{padding:8px 13px}.card{overflow:hidden;margin:16px 0}.card h2{font-size:15px;margin:0;padding:12px 16px;background:#101722;border-bottom:1px solid var(--line)}ul{list-style:none;margin:0;padding:0}.card>ul:not(.findings) li{padding:9px 16px;border-bottom:1px solid var(--line)}.finding{padding:14px 18px;border-bottom:1px solid var(--line);border-left:3px solid var(--blue)}.finding.critical{border-left-color:var(--red)}.finding.high{border-left-color:var(--orange)}.finding.warning{border-left-color:var(--yellow)}.finding h3{display:inline;font-size:15px}.finding p{margin:7px 0;color:#cbd5e1}.tag{display:inline-block;font-size:10px;font-weight:800;margin-right:8px;padding:2px 6px;border-radius:5px;background:#263244}.finding.critical .tag{background:var(--red);color:#111}.finding.high .tag{background:var(--orange);color:#111}.finding.warning .tag{background:var(--yellow);color:#111}code{display:block;overflow-wrap:anywhere;color:#c4b5fd}.notice{padding:12px;color:var(--yellow)}.empty{padding:30px;text-align:center;color:#86efac}footer{font-size:12px;text-align:center;margin-top:24px}
"#;
