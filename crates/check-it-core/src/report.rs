use crate::finding::Finding;
use crate::plan::OutputMode;

pub const SEVEN_DAYS_SECS: u64 = 7 * 86_400;

pub type WarningSummary = Vec<(String, usize)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolOutcome {
    Findings(Vec<Finding>),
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
    _outcomes: &[ToolOutcome],
    checked_files: usize,
    output_mode: OutputMode,
) -> Report {
    Report {
        checked_files,
        error_count: 0,
        warning_count: 0,
        stdout_groups: Vec::new(),
        log_warnings: Vec::new(),
        warning_summary: Vec::new(),
        environment_errors: Vec::new(),
        exit_outcome: ExitOutcome::Clean,
        strict: matches!(output_mode, OutputMode::Strict),
    }
}

pub fn format_warning_log(_meta: &WarningLogMeta, _warnings: &[Finding]) -> WarningLogEntry {
    WarningLogEntry {
        file_name: String::new(),
        content: String::new(),
    }
}

pub fn select_logs_to_prune(
    _candidates: &[LogCandidate],
    _now_epoch_secs: u64,
    _retention_secs: u64,
) -> PrunePlan {
    PrunePlan {
        remove: Vec::new(),
        keep: Vec::new(),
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
        build_finding(path, line, (Severity::Error, rule))
    }

    fn warn_finding(path: &str, line: usize, rule: &str) -> Finding {
        build_finding(path, line, (Severity::Warning, rule))
    }

    fn build_finding(path: &str, line: usize, meta: (Severity, &str)) -> Finding {
        let (severity, rule) = meta;
        Finding {
            tool: "clippy".to_owned(),
            rule: rule.to_owned(),
            severity,
            kind: FindingKind::Rule,
            location: Location::new(path, line).expect("valid location"),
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
        let group_rules: Vec<_> = report.stdout_groups[0]
            .findings
            .iter()
            .map(|f| f.rule.as_str())
            .collect();
        assert_eq!(report.stdout_groups.len(), 1);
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
        assert!(entry.content.contains("src/lib.rs:9"));
        assert!(entry.content.contains("w_rule"));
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
}
