use std::collections::BTreeMap;
use std::num::NonZeroUsize;

use crate::error::CoreError;
use crate::plan::ScopeMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct LineRange {
    start: usize,
    end: usize,
}

impl LineRange {
    pub fn new(start: usize, end: usize) -> Result<Self, CoreError> {
        Ok(Self { start, end })
    }

    pub fn start(self) -> usize {
        self.start
    }

    pub fn end(self) -> usize {
        self.end
    }

    pub fn contains(self, line: usize) -> bool {
        line >= self.start && line <= self.end
    }

    pub fn overlaps(self, other: Self) -> bool {
        self.start <= other.end && other.start <= self.end
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Location {
    path: String,
    line: Option<NonZeroUsize>,
}

impl Location {
    pub fn new(path: impl Into<String>, line: usize) -> Result<Self, CoreError> {
        Ok(Self {
            path: path.into(),
            line: NonZeroUsize::new(line),
        })
    }

    pub fn file_level(path: impl Into<String>) -> Result<Self, CoreError> {
        Ok(Self {
            path: path.into(),
            line: None,
        })
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn line(&self) -> Option<usize> {
        self.line.map(NonZeroUsize::get)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileDiff {
    Tracked(Vec<LineRange>),
    WholeFile,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiffScope {
    files: BTreeMap<String, FileDiff>,
}

impl DiffScope {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, path: impl Into<String>, diff: FileDiff) -> Result<(), CoreError> {
        self.files.insert(path.into(), diff);
        Ok(())
    }

    pub fn get(&self, path: &str) -> Option<&FileDiff> {
        self.files.get(path)
    }

    pub fn file_count(&self) -> usize {
        self.files.len()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FindingKind {
    Rule,
    Format,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub tool: String,
    pub rule: String,
    pub severity: Severity,
    pub kind: FindingKind,
    pub location: Location,
    pub message: String,
    pub end_line: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShadowRule {
    pub error_rule: String,
    pub warning_rule: String,
}

pub fn filter_findings_by_scope(
    findings: &[Finding],
    _scope: &DiffScope,
    _scope_mode: ScopeMode,
) -> Vec<Finding> {
    findings.to_vec()
}

pub fn apply_shadow_rules(findings: &[Finding], _rules: &[ShadowRule]) -> Vec<Finding> {
    findings.to_vec()
}

pub fn deduplicate_findings(findings: &[Finding]) -> Vec<Finding> {
    findings.to_vec()
}

pub fn collapse_format_findings(findings: &[Finding]) -> Vec<Finding> {
    findings.to_vec()
}

#[cfg(test)]
mod tests {
    use super::{
        DiffScope, FileDiff, Finding, FindingKind, LineRange, Location, Severity, ShadowRule,
        apply_shadow_rules, collapse_format_findings, deduplicate_findings,
        filter_findings_by_scope,
    };
    use crate::error::CoreError;
    use crate::plan::ScopeMode;

    fn rule_finding(path: &str, line: usize, severity: Severity, rule: &str) -> Finding {
        Finding {
            tool: "clippy".to_owned(),
            rule: rule.to_owned(),
            severity,
            kind: FindingKind::Rule,
            location: Location::new(path, line).expect("valid location"),
            message: format!("{rule} message"),
            end_line: None,
        }
    }

    fn format_finding(path: &str, line: usize) -> Finding {
        Finding {
            tool: "rustfmt".to_owned(),
            rule: "rustfmt".to_owned(),
            severity: Severity::Error,
            kind: FindingKind::Format,
            location: Location::new(path, line).expect("valid location"),
            message: "check-it --format".to_owned(),
            end_line: None,
        }
    }

    #[test]
    fn line_range_rejects_zero_or_inverted_bounds() {
        assert_eq!(
            LineRange::new(0, 3),
            Err(CoreError::InvalidLineRange { start: 0, end: 3 })
        );
        assert_eq!(
            LineRange::new(5, 2),
            Err(CoreError::InvalidLineRange { start: 5, end: 2 })
        );
        let valid = LineRange::new(2, 4).expect("valid line range");
        assert!(valid.contains(2) && valid.contains(4) && !valid.contains(5));
    }

    #[test]
    fn location_normalizes_separators_and_relative_prefix() {
        let win = Location::new(r".\src\nested\lib.rs", 12).expect("normalized windows path");
        let rel = Location::new("./src/main.rs", 1).expect("normalized relative path");
        assert_eq!(win.path(), "src/nested/lib.rs");
        assert_eq!(win.line(), Some(12));
        assert_eq!(rel.path(), "src/main.rs");
        assert_eq!(
            Location::new("src/lib.rs", 0),
            Err(CoreError::InvalidLine { line: 0 })
        );
        assert!(Location::new("   ", 1).is_err());
        assert!(Location::new("../outside.rs", 1).is_err());
    }

    #[test]
    fn filters_findings_to_diff_scope_and_includes_whole_untracked_file() {
        let mut scope = DiffScope::new();
        let range = LineRange::new(10, 15).expect("valid range");
        scope
            .insert(r".\src\lib.rs", FileDiff::Tracked(vec![range]))
            .expect("insert");
        scope
            .insert("src/new.rs", FileDiff::WholeFile)
            .expect("insert");
        let findings = vec![
            rule_finding("src/lib.rs", 12, Severity::Error, "in_diff"),
            rule_finding("src/lib.rs", 3, Severity::Error, "outside_diff"),
            rule_finding("src/new.rs", 99, Severity::Warning, "untracked"),
            rule_finding("src/other.rs", 1, Severity::Error, "untouched"),
        ];
        let filtered = filter_findings_by_scope(&findings, &scope, ScopeMode::ChangedLines);
        let rules: Vec<_> = filtered.iter().map(|f| f.rule.as_str()).collect();
        assert_eq!(rules, vec!["in_diff", "untracked"]);
    }

    #[test]
    fn shadows_warning_only_for_configured_rule_pair_on_same_location() {
        let rules = vec![ShadowRule {
            error_rule: "err_rule".to_owned(),
            warning_rule: "warn_rule".to_owned(),
        }];
        let findings = vec![
            rule_finding("src/lib.rs", 10, Severity::Error, "err_rule"),
            rule_finding("src/lib.rs", 10, Severity::Warning, "warn_rule"),
            rule_finding("src/lib.rs", 11, Severity::Warning, "warn_rule"),
            rule_finding("src/lib.rs", 10, Severity::Warning, "other_warn"),
        ];
        let remaining = apply_shadow_rules(&findings, &rules);
        let summary: Vec<_> = remaining
            .iter()
            .map(|f| (f.rule.as_str(), f.location.line()))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("err_rule", Some(10)),
                ("warn_rule", Some(11)),
                ("other_warn", Some(10)),
            ]
        );
    }

    #[test]
    fn deduplicates_identical_findings_and_collapses_format_findings_per_file() {
        let dup = rule_finding("src/lib.rs", 4, Severity::Error, "r1");
        let input = vec![
            dup.clone(),
            dup,
            format_finding("src/lib.rs", 3),
            format_finding("src/lib.rs", 1),
        ];
        let deduped = deduplicate_findings(&input);
        let collapsed = collapse_format_findings(&deduped);
        assert_eq!(deduped.len(), 3);
        assert_eq!(collapsed.len(), 2);
        let fmt = &collapsed[1];
        assert_eq!(fmt.kind, FindingKind::Format);
        assert!(fmt.message.contains("Not formatted"));
        assert!(fmt.message.contains("1, 3"));
    }
}
