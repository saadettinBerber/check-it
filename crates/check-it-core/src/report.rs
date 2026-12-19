use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::finding::{Finding, Severity};
use crate::plan::OutputMode;

pub const SEVEN_DAYS_SECS: u64 = 7 * 86_400;

pub type WarningSummary = Vec<(String, usize)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolOutcome {
    Findings(Vec<Finding>),
    ScopedFindings(Vec<Finding>),
    EnvironmentError { tool: String, message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitOutcome {
    Clean,
    CheckFailure,
    EnvironmentError,
}

impl ExitOutcome {
    pub fn code(self) -> u8 {
        match self {
            Self::Clean => 0,
            Self::CheckFailure => 1,
            Self::EnvironmentError => 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileGroup {
    pub file: String,
    pub findings: Vec<Finding>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub checked_files: usize,
    pub error_count: usize,
    pub warning_count: usize,
    pub stdout_groups: Vec<FileGroup>,
    pub log_warnings: Vec<Finding>,
    pub warning_summary: WarningSummary,
    pub environment_errors: Vec<String>,
    pub exit_outcome: ExitOutcome,
    pub strict: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarningLogMeta {
    pub timestamp: String,
    pub pid: u32,
    pub seq: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarningLogEntry {
    pub file_name: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogCandidate {
    pub file_name: String,
    pub modified_epoch_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrunePlan {
    pub remove: Vec<String>,
    pub keep: Vec<String>,
}

pub fn build_report(
    outcomes: &[ToolOutcome],
    checked_files: usize,
    output_mode: OutputMode,
) -> Report {
    let (findings, environment_errors) = partition_outcomes(outcomes);
    let (errors, warnings) = partition_severity(&findings);
    let strict = matches!(output_mode, OutputMode::Strict);
    let counts = FindingCounts {
        errors: errors.len(),
        warnings: warnings.len(),
    };
    let exit_outcome = resolve_exit_outcome(&environment_errors, counts, output_mode);
    let warning_summary = summarize_warnings(&warnings);
    Report {
        checked_files,
        error_count: counts.errors,
        warning_count: counts.warnings,
        stdout_groups: build_stdout_groups(&findings, &errors, output_mode),
        log_warnings: if strict { Vec::new() } else { warnings },
        warning_summary,
        environment_errors,
        exit_outcome,
        strict,
    }
}

pub fn format_warning_log(meta: &WarningLogMeta, warnings: &[Finding]) -> WarningLogEntry {
    let file_name = format!("{}-{}-{}.log", meta.timestamp, meta.pid, meta.seq);
    let lines: Vec<String> = warnings.iter().map(format_warning_line).collect();
    let content = if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    };
    WarningLogEntry { file_name, content }
}

pub fn select_logs_to_prune(
    candidates: &[LogCandidate],
    now_epoch_secs: u64,
    retention_secs: u64,
) -> PrunePlan {
    let mut remove = Vec::new();
    let mut keep = Vec::new();
    for candidate in candidates {
        let age = now_epoch_secs.saturating_sub(candidate.modified_epoch_secs);
        if age > retention_secs {
            remove.push(candidate.file_name.clone());
        } else {
            keep.push(candidate.file_name.clone());
        }
    }
    PrunePlan { remove, keep }
}

fn partition_outcomes(outcomes: &[ToolOutcome]) -> (Vec<Finding>, Vec<String>) {
    let mut findings = Vec::new();
    let mut errors = Vec::new();
    for outcome in outcomes {
        match outcome {
            ToolOutcome::Findings(items) | ToolOutcome::ScopedFindings(items) => {
                findings.extend(items.iter().cloned());
            }
            ToolOutcome::EnvironmentError { tool, message } => {
                errors.push(format!("{tool}: {message}"));
            }
        }
    }
    (findings, errors)
}

fn partition_severity(findings: &[Finding]) -> (Vec<Finding>, Vec<Finding>) {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    for finding in findings {
        match finding.severity {
            Severity::Error => errors.push(finding.clone()),
            Severity::Warning => warnings.push(finding.clone()),
        }
    }
    warnings.sort_by(compare_findings);
    (errors, warnings)
}

fn build_stdout_groups(
    all_findings: &[Finding],
    errors: &[Finding],
    output_mode: OutputMode,
) -> Vec<FileGroup> {
    let source = match output_mode {
        OutputMode::Default => errors,
        OutputMode::Strict => all_findings,
    };
    group_by_file(source)
}

fn group_by_file(findings: &[Finding]) -> Vec<FileGroup> {
    let mut map: BTreeMap<String, Vec<Finding>> = BTreeMap::new();
    for finding in findings {
        map.entry(finding.location.path().to_owned())
            .or_default()
            .push(finding.clone());
    }
    map.into_iter()
        .map(|(file, mut items)| {
            items.sort_by(compare_findings);
            FileGroup {
                file,
                findings: items,
            }
        })
        .collect()
}

fn compare_findings(left: &Finding, right: &Finding) -> Ordering {
    let line_ord = left
        .location
        .line()
        .unwrap_or(0)
        .cmp(&right.location.line().unwrap_or(0));
    let sev_ord = severity_rank(left.severity).cmp(&severity_rank(right.severity));
    line_ord
        .then(sev_ord)
        .then_with(|| left.rule.cmp(&right.rule))
        .then_with(|| left.message.cmp(&right.message))
}

fn severity_rank(severity: Severity) -> u8 {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
    }
}

fn summarize_warnings(warnings: &[Finding]) -> WarningSummary {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for warning in warnings {
        *counts.entry(warning.rule.clone()).or_insert(0) += 1;
    }
    let mut summary: WarningSummary = counts.into_iter().collect();
    summary.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    summary
}

#[derive(Debug, Clone, Copy)]
struct FindingCounts {
    errors: usize,
    warnings: usize,
}

fn resolve_exit_outcome(
    env_errors: &[String],
    counts: FindingCounts,
    output_mode: OutputMode,
) -> ExitOutcome {
    if !env_errors.is_empty() {
        return ExitOutcome::EnvironmentError;
    }
    let strict_warning = matches!(output_mode, OutputMode::Strict) && counts.warnings > 0;
    if counts.errors > 0 || strict_warning {
        ExitOutcome::CheckFailure
    } else {
        ExitOutcome::Clean
    }
}

fn format_warning_line(finding: &Finding) -> String {
    let path = finding.location.path();
    match finding.location.line() {
        Some(line) => format!(
            "{path}:{line} [{}/{}] {}",
            finding.tool, finding.rule, finding.message
        ),
        None => format!(
            "{path} [{}/{}] {}",
            finding.tool, finding.rule, finding.message
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ExitOutcome, LogCandidate, SEVEN_DAYS_SECS, ToolOutcome, WarningLogMeta, build_report,
        format_warning_log, select_logs_to_prune,
    };
    use crate::finding::{Finding, FindingKind, Location, Severity};
    use crate::plan::OutputMode;

    fn err_finding(path: &str, line: usize, rule: &str) -> Finding {
        let location = Location::new(path, line).expect("valid location");
        build_finding(location, Severity::Error, rule)
    }

    fn warn_finding(path: &str, line: usize, rule: &str) -> Finding {
        let location = Location::new(path, line).expect("valid location");
        build_finding(location, Severity::Warning, rule)
    }

    fn build_finding(location: Location, severity: Severity, rule: &str) -> Finding {
        Finding {
            tool: "clippy".to_owned(),
            rule: rule.to_owned(),
            severity,
            kind: FindingKind::Rule,
            location,
            message: format!("{rule} hit"),
            end_line: None,
        }
    }

    fn mixed_outcomes() -> Vec<ToolOutcome> {
        vec![ToolOutcome::Findings(vec![
            warn_finding("src/a.rs", 2, "warn_a"),
            err_finding("src/a.rs", 5, "err_a"),
            warn_finding("src/b.rs", 1, "warn_a"),
        ])]
    }

    #[test]
    fn groups_only_errors_in_default_mode_and_moves_warnings_to_log() {
        let report = build_report(&mixed_outcomes(), 2, OutputMode::Default);
        assert_eq!(report.stdout_groups.len(), 1);
        let group_rules: Vec<_> = report.stdout_groups[0]
            .findings
            .iter()
            .map(|f| f.rule.as_str())
            .collect();
        assert_eq!(report.stdout_groups[0].file, "src/a.rs");
        assert_eq!(group_rules, vec!["err_a"]);
        assert_eq!(report.log_warnings.len(), 2);
        assert_eq!(report.warning_summary, vec![("warn_a".to_owned(), 2)]);
        assert_eq!(report.exit_outcome.code(), 1);
        assert!(!report.strict);
    }

    #[test]
    fn strict_mode_promotes_warnings_to_stdout_and_exits_one() {
        let outcomes = vec![ToolOutcome::Findings(vec![warn_finding(
            "src/a.rs",
            3,
            "warn_only",
        )])];
        let report = build_report(&outcomes, 1, OutputMode::Strict);
        assert!(report.strict);
        assert_eq!(report.error_count, 0);
        assert_eq!(report.warning_count, 1);
        assert_eq!(report.stdout_groups.len(), 1);
        assert_eq!(report.stdout_groups[0].file, "src/a.rs");
        assert_eq!(report.stdout_groups[0].findings[0].rule, "warn_only");
        assert!(report.log_warnings.is_empty());
        assert_eq!(report.exit_outcome, ExitOutcome::CheckFailure);
        assert_eq!(report.exit_outcome.code(), 1);
    }

    #[test]
    fn environment_error_always_overrides_findings_with_exit_two() {
        let outcomes = vec![
            ToolOutcome::Findings(vec![err_finding("src/a.rs", 1, "err_a")]),
            ToolOutcome::EnvironmentError {
                tool: "clippy".to_owned(),
                message: "not installed".to_owned(),
            },
        ];
        let report = build_report(&outcomes, 1, OutputMode::Strict);
        assert_eq!(report.exit_outcome, ExitOutcome::EnvironmentError);
        assert_eq!(report.exit_outcome.code(), 2);
        assert_eq!(report.environment_errors, vec!["clippy: not installed"]);
    }

    #[test]
    fn formats_warning_log_name_and_content_from_parameters() {
        let meta = WarningLogMeta {
            timestamp: "2026-12-20_01-02-03".to_owned(),
            pid: 4242,
            seq: 7,
        };
        let warnings = vec![warn_finding("src/lib.rs", 9, "w_rule")];
        let entry = format_warning_log(&meta, &warnings);
        assert_eq!(entry.file_name, "2026-12-20_01-02-03-4242-7.log");
        assert_eq!(entry.content, "src/lib.rs:9 [clippy/w_rule] w_rule hit\n");
    }

    #[test]
    fn selects_warning_logs_older_than_seven_days_for_pruning() {
        let now = 1_000_000;
        let candidates = vec![
            LogCandidate {
                file_name: "old.log".to_owned(),
                modified_epoch_secs: now - SEVEN_DAYS_SECS - 1,
            },
            LogCandidate {
                file_name: "exact.log".to_owned(),
                modified_epoch_secs: now - SEVEN_DAYS_SECS,
            },
            LogCandidate {
                file_name: "fresh.log".to_owned(),
                modified_epoch_secs: now - 60,
            },
        ];
        let plan = select_logs_to_prune(&candidates, now, SEVEN_DAYS_SECS);
        assert_eq!(plan.remove, vec!["old.log"]);
        assert_eq!(plan.keep, vec!["exact.log", "fresh.log"]);
    }

    #[test]
    fn handles_scoped_findings_identically_to_findings() {
        let outcomes = vec![ToolOutcome::ScopedFindings(vec![
            err_finding("src/a.rs", 5, "err_scoped"),
            warn_finding("src/a.rs", 2, "warn_scoped"),
        ])];

        let report = build_report(&outcomes, 1, OutputMode::Default);

        assert_eq!(report.error_count, 1);
        assert_eq!(report.warning_count, 1);
        assert_eq!(report.stdout_groups.len(), 1);
        assert_eq!(report.stdout_groups[0].findings[0].rule, "err_scoped");
        assert_eq!(report.log_warnings[0].rule, "warn_scoped");
        assert_eq!(report.exit_outcome, ExitOutcome::CheckFailure);
    }
}
