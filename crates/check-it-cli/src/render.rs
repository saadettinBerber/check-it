//! Pure text rendering for `stdout` summaries, grouped findings, and warning log lines.

use std::cmp::Ordering;
use std::path::Path;

use check_it_core::{FileGroup, Finding, FindingKind, Report, Severity, WarningSummary};
use serde_json::{Value, json};

const JSON_SCHEMA_VERSION: u32 = 1;

/// Renders the short summary printed when a diff-scoped run has no changed files.
pub fn render_no_changes() -> String {
    "check-it: no changed files\n".to_owned()
}

/// Renders the schema v1 JSON payload for a diff-scoped run with no changed files.
pub fn render_json_no_changes() -> String {
    let value = json!({
        "schema_version": JSON_SCHEMA_VERSION,
        "checked_files": 0,
        "error_count": 0,
        "warning_count": 0,
        "strict": false,
        "exit_code": 0,
        "warning_log_path": Value::Null,
        "findings": [],
        "warning_summary": [],
        "environment_errors": [],
    });
    encode_json_value(&value)
}

/// Renders the schema v1 JSON payload combining all errors and warnings deterministically.
pub fn render_json_report(report: &Report, warning_log_path: Option<&Path>) -> String {
    let findings: Vec<Value> = sorted_all_findings(report)
        .into_iter()
        .map(finding_to_json)
        .collect();
    let warning_summary: Vec<Value> = report
        .warning_summary
        .iter()
        .map(|(rule, count)| json!({ "rule": rule, "count": count }))
        .collect();
    let log_path = warning_log_path
        .map(|path| Value::String(path.display().to_string()))
        .unwrap_or(Value::Null);
    let value = json!({
        "schema_version": JSON_SCHEMA_VERSION,
        "checked_files": report.checked_files,
        "error_count": report.error_count,
        "warning_count": report.warning_count,
        "strict": report.strict,
        "exit_code": report.exit_outcome.code(),
        "warning_log_path": log_path,
        "findings": findings,
        "warning_summary": warning_summary,
        "environment_errors": report.environment_errors,
    });
    encode_json_value(&value)
}

/// Renders the summary line, grouped findings, and optional warning-log summary.
pub fn render_report(report: &Report, warning_log_path: Option<&Path>) -> String {
    let mut out = String::new();
    out.push_str(&format_summary(report));
    out.push('\n');
    for group in &report.stdout_groups {
        append_file_group(&mut out, group);
    }
    if let Some(log_line) = format_warning_summary_line(report, warning_log_path) {
        out.push_str(&log_line);
        out.push('\n');
    }
    out
}

fn format_summary(report: &Report) -> String {
    if report.error_count == 0 && report.warning_count == 0 {
        return format!("check-it: {} files — OK", report.checked_files);
    }
    format!(
        "check-it: {} files — {} error(s), {} warning(s)",
        report.checked_files, report.error_count, report.warning_count
    )
}

fn append_file_group(out: &mut String, group: &FileGroup) {
    out.push_str(&group.file);
    out.push('\n');
    for finding in &group.findings {
        out.push_str(&format_finding_line(finding));
        out.push('\n');
    }
}

fn format_finding_line(finding: &Finding) -> String {
    let level = severity_label(finding.severity);
    match finding.location.line() {
        Some(line) => format!("  :{line} {level} [{}] {}", finding.rule, finding.message),
        None => format!("  {level} [{}] {}", finding.rule, finding.message),
    }
}

fn format_warning_summary_line(report: &Report, warning_log_path: Option<&Path>) -> Option<String> {
    if report.strict || report.log_warnings.is_empty() {
        return None;
    }
    let path = warning_log_path?;
    let counts = format_warning_counts(&report.warning_summary);
    Some(format!("warnings: {counts} -> {}", path.display()))
}

fn format_warning_counts(summary: &WarningSummary) -> String {
    summary
        .iter()
        .map(|(rule, count)| format!("{rule}({count})"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn severity_label(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "ERROR",
        Severity::Warning => "WARNING",
    }
}

fn severity_json_label(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
    }
}

fn kind_json_label(kind: FindingKind) -> &'static str {
    match kind {
        FindingKind::Rule => "rule",
        FindingKind::Format => "format",
    }
}

fn severity_rank(severity: Severity) -> u8 {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
    }
}

fn sorted_all_findings(report: &Report) -> Vec<&Finding> {
    let mut findings: Vec<&Finding> = report
        .stdout_groups
        .iter()
        .flat_map(|group| group.findings.iter())
        .chain(report.log_warnings.iter())
        .collect();
    findings.sort_by(|left, right| compare_findings_json(left, right));
    findings
}

fn compare_findings_json(left: &Finding, right: &Finding) -> Ordering {
    left.location
        .path()
        .cmp(right.location.path())
        .then_with(|| {
            left.location
                .line()
                .unwrap_or(0)
                .cmp(&right.location.line().unwrap_or(0))
        })
        .then_with(|| severity_rank(left.severity).cmp(&severity_rank(right.severity)))
        .then_with(|| left.rule.cmp(&right.rule))
        .then_with(|| left.message.cmp(&right.message))
}

fn finding_to_json(finding: &Finding) -> Value {
    json!({
        "tool": finding.tool,
        "rule": finding.rule,
        "severity": severity_json_label(finding.severity),
        "kind": kind_json_label(finding.kind),
        "file": finding.location.path(),
        "line": finding.location.line(),
        "end_line": finding.end_line,
        "message": finding.message,
    })
}

fn encode_json_value(value: &Value) -> String {
    let mut text = serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string());
    text.push('\n');
    text
}
