//! Pure text rendering for `stdout` summaries, grouped findings, and warning log lines.

use std::path::Path;

use check_it_core::{FileGroup, Finding, Report, Severity, WarningSummary};

/// Renders the short summary printed when a diff-scoped run has no changed files.
pub fn render_no_changes() -> String {
    "check-it: no changed files\n".to_owned()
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
