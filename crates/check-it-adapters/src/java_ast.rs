//! Checkstyle AST (`-t`) parsing and Java diff-to-method scope mapping.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use check_it_core::{DiffScope, FileDiff, LineRange, ScopeMode};
use check_it_platform::{CommandRunner, CommandSpec, normalize_relative_path};

use crate::context::{apply_env_map, concise_failure_message};

const MAIN_SOURCE_SEGMENT: &str = "src/main/java/";
const TEST_SOURCE_SEGMENT: &str = "src/test/java/";
const TYPE_TOKENS: &[&str] = &[
    "CLASS_DEF",
    "INTERFACE_DEF",
    "ENUM_DEF",
    "RECORD_DEF",
    "ANNOTATION_DEF",
];
const MEMBER_TOKENS: &[&str] = &["METHOD_DEF", "CTOR_DEF", "COMPACT_CTOR_DEF"];

/// Source line span of a Java method, constructor, or record component header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodRange {
    pub class_name: String,
    pub method_name: String,
    pub start: usize,
    pub end: usize,
    pub type_line: usize,
    pub is_record_header: bool,
}

/// Optional execution context for invoking Checkstyle AST mode (`-t`).
#[derive(Debug, Clone, Copy)]
pub struct AstRequest<'a> {
    pub jar_path: &'a Path,
    pub cwd: Option<&'a Path>,
    pub step_env: Option<&'a BTreeMap<String, String>>,
}

/// Parses Checkstyle `-t` syntax tree output into method, constructor, and record header ranges.
pub fn parse_checkstyle_ast(file_path: &str, ast_output: &str) -> Vec<MethodRange> {
    let package = package_of(file_path);
    let mut parser = AstParser::new(&package);
    for line in ast_output.lines() {
        if let Some(node) = parse_ast_line(line) {
            parser.visit(node);
        }
    }
    parser.finish()
}

/// Returns `true` when `path` is a Java main or test source excluding module/package info files.
pub fn is_java_source(path: &str) -> bool {
    let normalized = normalize_relative_path(path);
    if !normalized.ends_with(".java") || is_metadata_java_file(&normalized) {
        return false;
    }
    has_source_segment(&normalized, MAIN_SOURCE_SEGMENT)
        || has_source_segment(&normalized, TEST_SOURCE_SEGMENT)
}

/// Returns `true` when `path` is a Java source file under `src/test/java/`.
pub fn is_java_test_source(path: &str) -> bool {
    let normalized = normalize_relative_path(path);
    is_java_source(&normalized) && has_source_segment(&normalized, TEST_SOURCE_SEGMENT)
}

/// Derives the fully qualified Java class name from a `src/{main,test}/java/...` path.
pub fn class_name_from_path(path: &str) -> String {
    let normalized = normalize_relative_path(path);
    let relative = strip_source_root(&normalized);
    let without_ext = relative.strip_suffix(".java").unwrap_or(relative);
    without_ext.replace('/', ".")
}

/// Filters `ranges` to those overlapping `file_diff` (or returns all for `WholeFile`).
pub fn changed_method_ranges(ranges: &[MethodRange], file_diff: &FileDiff) -> Vec<MethodRange> {
    match file_diff {
        FileDiff::WholeFile => ranges.to_vec(),
        FileDiff::Tracked(line_ranges) => ranges
            .iter()
            .filter(|range| overlaps_any(range, line_ranges))
            .cloned()
            .collect(),
    }
}

pub(crate) fn filter_changed_ranges(
    scope: Option<&DiffScope>,
    ranges_by_file: BTreeMap<String, Vec<MethodRange>>,
) -> BTreeMap<String, Vec<MethodRange>> {
    let mut changed = BTreeMap::new();
    let Some(scope) = scope else {
        return changed;
    };
    for (file, ranges) in ranges_by_file {
        let Some(diff) = scope.get(&file) else {
            continue;
        };
        let matched = changed_method_ranges(&ranges, diff);
        if !matched.is_empty() {
            changed.insert(file, matched);
        }
    }
    changed
}

/// Builds deduplicated `law-of-demeter` targets in deterministic order.
pub fn lod_targets(
    ranges_by_file: &BTreeMap<String, Vec<MethodRange>>,
    scope_mode: ScopeMode,
) -> Vec<String> {
    match scope_mode {
        ScopeMode::WholeFile => {
            dedup_push(ranges_by_file.keys().map(|file| class_name_from_path(file)))
        }
        ScopeMode::ChangedLines => dedup_push(
            ranges_by_file
                .values()
                .flat_map(|ranges| ranges.iter())
                .filter(|range| !range.is_record_header && !range.method_name.is_empty())
                .map(|range| format!("{}#{}", range.class_name, range.method_name)),
        ),
    }
}

/// Runs `java -jar <jar_path> -t <file>` for each file and returns parsed ranges by file path.
pub fn run_checkstyle_ast(
    jar_path: &Path,
    files: &[String],
    runner: &dyn CommandRunner,
) -> Result<BTreeMap<String, Vec<MethodRange>>, String> {
    let request = AstRequest {
        jar_path,
        cwd: None,
        step_env: None,
    };
    run_checkstyle_ast_in(&request, files, runner)
}

/// Runs Checkstyle `-t` with optional working directory and step environment overrides.
pub fn run_checkstyle_ast_in(
    request: &AstRequest<'_>,
    files: &[String],
    runner: &dyn CommandRunner,
) -> Result<BTreeMap<String, Vec<MethodRange>>, String> {
    let mut ranges_by_file = BTreeMap::new();
    for file in files {
        let spec = build_ast_command(request, file);
        let output = runner
            .run(&spec)
            .map_err(|err| format!("checkstyle AST failed for {file}: {err}"))?;
        if output.exit_code != 0 {
            let fallback = format!("checkstyle AST exited with status {}", output.exit_code);
            return Err(concise_failure_message(&output, fallback));
        }
        let ranges = parse_checkstyle_ast(file, &output.stdout);
        ranges_by_file.insert(file.clone(), ranges);
    }
    Ok(ranges_by_file)
}

struct AstNode<'a> {
    depth: usize,
    token: &'a str,
    text: &'a str,
    line: usize,
}

struct TypeFrame {
    depth: usize,
    line: usize,
    name: Option<String>,
}

struct AstParser<'a> {
    package: &'a str,
    types: Vec<TypeFrame>,
    open: Option<MethodRange>,
    open_depth: usize,
    found: Vec<MethodRange>,
}

impl<'a> AstParser<'a> {
    fn new(package: &'a str) -> Self {
        Self {
            package,
            types: Vec::new(),
            open: None,
            open_depth: 0,
            found: Vec::new(),
        }
    }

    fn visit(&mut self, node: AstNode<'_>) {
        self.close_if_finished(node.depth);
        if self.extend_open_member(&node) {
            return;
        }
        self.pop_finished_types(node.depth);
        let member_depth = self.member_depth();
        if TYPE_TOKENS.contains(&node.token) && node.depth == member_depth {
            self.push_type(node.depth, node.line);
        } else if node.token == "IDENT" && self.is_type_ident_depth(node.depth) {
            self.record_type_name(node.text);
        } else if node.token == "RECORD_COMPONENTS" && self.is_type_ident_depth(node.depth) {
            self.open_record_header(node.depth, node.line);
        } else if MEMBER_TOKENS.contains(&node.token) && self.is_member_slot(node.depth) {
            self.open_callable(&node);
        }
    }

    fn finish(mut self) -> Vec<MethodRange> {
        if let Some(range) = self.open.take() {
            self.found.push(range);
        }
        self.found
    }

    fn close_if_finished(&mut self, depth: usize) {
        if self.open.is_some()
            && depth <= self.open_depth
            && let Some(range) = self.open.take()
        {
            self.found.push(range);
        }
    }

    fn extend_open_member(&mut self, node: &AstNode<'_>) -> bool {
        let Some(open) = self.open.as_mut() else {
            return false;
        };
        open.end = open.end.max(node.line);
        if open.method_name.is_empty()
            && !open.is_record_header
            && node.token == "IDENT"
            && node.depth == self.open_depth + 1
        {
            open.method_name = node.text.to_owned();
        }
        true
    }

    fn pop_finished_types(&mut self, depth: usize) {
        while self.types.last().is_some_and(|frame| frame.depth >= depth) {
            self.types.pop();
        }
    }

    fn member_depth(&self) -> usize {
        self.types.last().map_or(1, |frame| frame.depth + 2)
    }

    fn is_type_ident_depth(&self, depth: usize) -> bool {
        self.types
            .last()
            .is_some_and(|frame| depth == frame.depth + 1)
    }

    fn is_member_slot(&self, depth: usize) -> bool {
        !self.types.is_empty() && depth == self.member_depth()
    }

    fn push_type(&mut self, depth: usize, line: usize) {
        self.types.push(TypeFrame {
            depth,
            line,
            name: None,
        });
    }

    fn record_type_name(&mut self, text: &str) {
        if let Some(frame) = self.types.last_mut()
            && frame.name.is_none()
        {
            frame.name = Some(text.to_owned());
        }
    }

    fn open_record_header(&mut self, depth: usize, line: usize) {
        let Some(type_line) = self.types.last().map(|frame| frame.line) else {
            return;
        };
        self.open_depth = depth;
        self.open = Some(MethodRange {
            class_name: self.qualified_class_name(),
            method_name: String::new(),
            start: type_line,
            end: line,
            type_line,
            is_record_header: true,
        });
    }

    fn open_callable(&mut self, node: &AstNode<'_>) {
        let Some(type_line) = self.types.last().map(|frame| frame.line) else {
            return;
        };
        let method_name = if node.token == "METHOD_DEF" {
            String::new()
        } else {
            "<init>".to_owned()
        };
        self.open_depth = node.depth;
        self.open = Some(MethodRange {
            class_name: self.qualified_class_name(),
            method_name,
            start: node.line,
            end: node.line,
            type_line,
            is_record_header: false,
        });
    }

    fn qualified_class_name(&self) -> String {
        let joined = self
            .types
            .iter()
            .filter_map(|frame| frame.name.as_deref())
            .collect::<Vec<_>>()
            .join("$");
        format!("{}{joined}", self.package)
    }
}

fn parse_ast_line(line: &str) -> Option<AstNode<'_>> {
    let prefix_len = line
        .bytes()
        .take_while(|byte| matches!(byte, b' ' | b'|' | b'`' | b'-'))
        .count();
    let rest = &line[prefix_len..];
    let (token, after_arrow) = rest.split_once(" -> ")?;
    if !is_token_name(token) {
        return None;
    }
    let (text, coords) = after_arrow.rsplit_once(" [")?;
    let line_num = parse_bracket_line(coords)?;
    Some(AstNode {
        depth: (prefix_len + 1) / 4,
        token,
        text,
        line: line_num,
    })
}

fn is_token_name(token: &str) -> bool {
    !token.is_empty()
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn parse_bracket_line(coords: &str) -> Option<usize> {
    let inner = coords.strip_suffix(']')?;
    let (line_str, col_str) = inner.split_once(':')?;
    let _col = col_str.parse::<usize>().ok()?;
    line_str.parse::<usize>().ok()
}

fn is_metadata_java_file(path: &str) -> bool {
    path.ends_with("/package-info.java")
        || path.ends_with("/module-info.java")
        || path == "package-info.java"
        || path == "module-info.java"
}

fn has_source_segment(path: &str, segment: &str) -> bool {
    path.starts_with(segment) || path.contains(&format!("/{segment}"))
}

fn strip_source_root(path: &str) -> &str {
    for segment in [MAIN_SOURCE_SEGMENT, TEST_SOURCE_SEGMENT] {
        if let Some(rest) = path.strip_prefix(segment) {
            return rest;
        }
        let needle = format!("/{segment}");
        if let Some(pos) = path.find(&needle) {
            return &path[pos + needle.len()..];
        }
    }
    path
}

fn package_of(file_path: &str) -> String {
    let class_name = class_name_from_path(file_path);
    match class_name.rsplit_once('.') {
        Some((pkg, _)) => format!("{pkg}."),
        None => String::new(),
    }
}

fn overlaps_any(range: &MethodRange, diff_ranges: &[LineRange]) -> bool {
    if range.start == 0 || range.end < range.start {
        return false;
    }
    diff_ranges
        .iter()
        .any(|diff| range.start <= diff.end() && diff.start() <= range.end)
}

pub(crate) fn dedup_push(items: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in items {
        if seen.insert(item.clone()) {
            out.push(item);
        }
    }
    out
}

fn build_ast_command(request: &AstRequest<'_>, file: &str) -> CommandSpec {
    let mut spec = CommandSpec::new("java")
        .arg("-jar")
        .arg(request.jar_path.as_os_str())
        .arg("-t")
        .arg(file);
    if let Some(cwd) = request.cwd {
        spec = spec.current_dir(cwd);
    }
    if let Some(step_env) = request.step_env {
        spec = apply_env_map(spec, step_env);
    }
    spec
}
