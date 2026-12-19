use std::collections::{BTreeMap, BTreeSet};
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
        if start == 0 || end < start {
            return Err(CoreError::InvalidLineRange { start, end });
        }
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
        let raw = path.into();
        let normalized = normalize_path(&raw)?;
        let line = NonZeroUsize::new(line).ok_or(CoreError::InvalidLine { line })?;
        Ok(Self {
            path: normalized,
            line: Some(line),
        })
    }

    pub fn file_level(path: impl Into<String>) -> Result<Self, CoreError> {
        let raw = path.into();
        Ok(Self {
            path: normalize_path(&raw)?,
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
        let raw = path.into();
        self.files.insert(normalize_path(&raw)?, diff);
        Ok(())
    }

    pub fn get(&self, path: &str) -> Option<&FileDiff> {
        self.files.get(path)
    }

    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &FileDiff)> {
        self.files.iter().map(|(path, diff)| (path.as_str(), diff))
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
    scope: &DiffScope,
    scope_mode: ScopeMode,
) -> Vec<Finding> {
    findings
        .iter()
        .filter(|finding| is_in_scope(finding, scope, scope_mode))
        .cloned()
        .collect()
}

pub fn apply_shadow_rules(findings: &[Finding], rules: &[ShadowRule]) -> Vec<Finding> {
    let error_keys: BTreeSet<RuleLocationKey<'_>> = findings
        .iter()
        .filter(|finding| finding.severity == Severity::Error)
        .map(|finding| {
            (
                finding.location.path(),
                finding.location.line(),
                finding.rule.as_str(),
            )
        })
        .collect();
    findings
        .iter()
        .filter(|finding| !is_shadowed(finding, rules, &error_keys))
        .cloned()
        .collect()
}

pub fn deduplicate_findings(findings: &[Finding]) -> Vec<Finding> {
    let mut seen = BTreeSet::new();
    findings
        .iter()
        .filter(|finding| seen.insert(finding_key(finding)))
        .cloned()
        .collect()
}

pub fn collapse_format_findings(findings: &[Finding]) -> Vec<Finding> {
    let mut grouped_formats: BTreeMap<String, Vec<&Finding>> = BTreeMap::new();
    let mut result = Vec::new();
    for finding in findings {
        match finding.kind {
            FindingKind::Rule => result.push(finding.clone()),
            FindingKind::Format => grouped_formats
                .entry(finding.location.path().to_owned())
                .or_default()
                .push(finding),
        }
    }
    for group in grouped_formats.into_values() {
        if let Some(collapsed) = build_collapsed_format(&group) {
            result.push(collapsed);
        }
    }
    result
}

fn normalize_path(raw: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim();
    let unified = trimmed.replace('\\', "/");
    if unified.is_empty() || unified.starts_with('/') {
        return Err(CoreError::InvalidPath {
            path: raw.to_owned(),
        });
    }
    let segments = collect_safe_segments(&unified, raw)?;
    if segments.is_empty() {
        return Err(CoreError::InvalidPath {
            path: raw.to_owned(),
        });
    }
    Ok(segments.join("/"))
}

fn collect_safe_segments<'a>(unified: &'a str, raw: &str) -> Result<Vec<&'a str>, CoreError> {
    let mut segments = Vec::new();
    for part in unified.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            if segments.pop().is_none() {
                return Err(CoreError::InvalidPath {
                    path: raw.to_owned(),
                });
            }
            continue;
        }
        segments.push(part);
    }
    Ok(segments)
}

fn is_in_scope(finding: &Finding, scope: &DiffScope, scope_mode: ScopeMode) -> bool {
    let Some(file_diff) = scope.get(finding.location.path()) else {
        return false;
    };
    match (file_diff, scope_mode) {
        (FileDiff::WholeFile, _) | (FileDiff::Tracked(_), ScopeMode::WholeFile) => true,
        (FileDiff::Tracked(ranges), ScopeMode::ChangedLines) => matches_ranges(finding, ranges),
    }
}

fn matches_ranges(finding: &Finding, ranges: &[LineRange]) -> bool {
    let Some(start) = finding.location.line() else {
        return true;
    };
    let end = finding.end_line.unwrap_or(start).max(start);
    let Ok(span) = LineRange::new(start, end) else {
        return false;
    };
    ranges.iter().any(|range| range.overlaps(span))
}

type RuleLocationKey<'a> = (&'a str, Option<usize>, &'a str);

fn is_shadowed(
    finding: &Finding,
    rules: &[ShadowRule],
    error_keys: &BTreeSet<RuleLocationKey<'_>>,
) -> bool {
    if finding.severity != Severity::Warning {
        return false;
    }
    rules.iter().any(|rule| {
        rule.warning_rule == finding.rule
            && error_keys.contains(&(
                finding.location.path(),
                finding.location.line(),
                rule.error_rule.as_str(),
            ))
    })
}

type FindingKey<'a> = (
    &'a str,
    &'a str,
    Severity,
    FindingKind,
    &'a str,
    Option<usize>,
    Option<usize>,
    &'a str,
);

fn finding_key(finding: &Finding) -> FindingKey<'_> {
    (
        finding.tool.as_str(),
        finding.rule.as_str(),
        finding.severity,
        finding.kind,
        finding.location.path(),
        finding.location.line(),
        finding.end_line,
        finding.message.as_str(),
    )
}

fn build_collapsed_format(group: &[&Finding]) -> Option<Finding> {
    let first = group.first()?;
    let lines = collect_sorted_lines(group);
    let location = build_collapsed_location(first.location.path(), &lines)?;
    let message = format_collapsed_message(&lines, first.message.trim());
    Some(Finding {
        tool: first.tool.clone(),
        rule: first.rule.clone(),
        severity: first.severity,
        kind: FindingKind::Format,
        location,
        message,
        end_line: None,
    })
}

fn collect_sorted_lines(group: &[&Finding]) -> Vec<usize> {
    let unique: BTreeSet<usize> = group.iter().filter_map(|f| f.location.line()).collect();
    unique.into_iter().collect()
}

fn build_collapsed_location(path: &str, lines: &[usize]) -> Option<Location> {
    match lines.first() {
        Some(&line) => Location::new(path, line).ok(),
        None => Location::file_level(path).ok(),
    }
}

fn format_collapsed_message(lines: &[usize], hint: &str) -> String {
    let prefix = if lines.is_empty() {
        "Not formatted".to_owned()
    } else {
        let joined: Vec<String> = lines.iter().map(usize::to_string).collect();
        format!("Not formatted (lines {})", joined.join(", "))
    };
    if hint.is_empty() {
        prefix
    } else if hint.starts_with("run ") {
        format!("{prefix}; {hint}")
    } else {
        format!("{prefix}; run {hint}")
    }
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

    fn rule_error(path: &str, line: usize, rule: &str) -> Finding {
        let location = Location::new(path, line).expect("valid location");
        build_rule_finding(location, Severity::Error, rule)
    }

    fn rule_warning(path: &str, line: usize, rule: &str) -> Finding {
        let location = Location::new(path, line).expect("valid location");
        build_rule_finding(location, Severity::Warning, rule)
    }

    fn build_rule_finding(location: Location, severity: Severity, rule: &str) -> Finding {
        Finding {
            tool: "clippy".to_owned(),
            rule: rule.to_owned(),
            severity,
            kind: FindingKind::Rule,
            location,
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

    fn summarize_rules(findings: &[Finding]) -> Vec<(&str, Option<usize>)> {
        findings
            .iter()
            .map(|f| (f.rule.as_str(), f.location.line()))
            .collect()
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
        assert!(valid.contains(2));
        assert!(valid.contains(4));
        assert!(!valid.contains(5));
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
        assert!(matches!(
            Location::new("   ", 1),
            Err(CoreError::InvalidPath { .. })
        ));
        assert!(matches!(
            Location::new("../outside.rs", 1),
            Err(CoreError::InvalidPath { .. })
        ));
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
            rule_error("src/lib.rs", 12, "in_diff"),
            rule_error("src/lib.rs", 3, "outside_diff"),
            rule_warning("src/new.rs", 99, "untracked"),
            rule_error("src/other.rs", 1, "untouched"),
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
            rule_error("src/lib.rs", 10, "err_rule"),
            rule_warning("src/lib.rs", 10, "warn_rule"),
            rule_warning("src/lib.rs", 11, "warn_rule"),
            rule_warning("src/lib.rs", 10, "other_warn"),
        ];
        let remaining = apply_shadow_rules(&findings, &rules);
        let expected = vec![
            ("err_rule", Some(10)),
            ("warn_rule", Some(11)),
            ("other_warn", Some(10)),
        ];
        assert_eq!(summarize_rules(&remaining), expected);
    }

    #[test]
    fn deduplicates_identical_findings_and_collapses_format_findings_per_file() {
        let dup = rule_error("src/lib.rs", 4, "r1");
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
