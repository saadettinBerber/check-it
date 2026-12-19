//! Pure text rendering for `stdout` summaries and file-grouped findings.

use check_it_core::{FileGroup, Finding, Report, Severity};

/// Renders the short summary printed when a diff-scoped run has no changed files.
pub fn render_no_changes() -> String {
    "check-it: no changed files\n".to_owned()
}

/// Renders the summary line and grouped findings for a completed report.
pub fn render_report(report: &Report) -> String {
    let mut out = String::new();
    out.push_str(&format_summary(report));
    out.push('\n');
    for group in &report.stdout_groups {
        append_file_group(&mut out, group);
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

fn severity_label(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "ERROR",
        Severity::Warning => "WARNING",
    }
}
