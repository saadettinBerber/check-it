//! Adapter for `cargo clippy --message-format=json` diagnostics and grading.

use std::fs;
use std::path::Path;

use check_it_core::{Finding, FindingKind, Location, Severity, StepSpec, ToolOutcome};
use check_it_platform::{CommandOutput, CommandRunner, CommandSpec};
use serde::Deserialize;

use crate::clippy_config::write_merged_clippy_toml;
use crate::context::{AdapterContext, concise_failure_message, relative_to_workspace};
use crate::item_end::item_end;

const TOOL_NAME: &str = "clippy";
const TOO_MANY_LINES_ERROR_THRESHOLD: usize = 20;
const DEFAULT_BASE_ARGS: &[&str] = &["--workspace", "--all-targets"];

const DEFAULT_CLIPPY_LINTS: &[&str] = &[
    "too_many_lines",
    "too_many_arguments",
    "fn_params_excessive_bools",
    "struct_excessive_bools",
    "unwrap_used",
    "expect_used",
    "panic",
    "print_stdout",
    "print_stderr",
    "dbg_macro",
    "let_underscore_must_use",
    "wildcard_imports",
];

const ERROR_LINTS: &[&str] = &[
    "too_many_arguments",
    "unwrap_used",
    "expect_used",
    "panic",
    "dbg_macro",
    "let_underscore_must_use",
];

const WARN_LINTS: &[&str] = &[
    "fn_params_excessive_bools",
    "struct_excessive_bools",
    "print_stdout",
    "print_stderr",
    "wildcard_imports",
];

const TEST_ONLY_LINTS: &[&str] = &[
    "unwrap_used",
    "expect_used",
    "panic",
    "print_stdout",
    "print_stderr",
    "dbg_macro",
];

const END_LINE_LINTS: &[&str] = &[
    "too_many_lines",
    "too_many_arguments",
    "fn_params_excessive_bools",
    "struct_excessive_bools",
];

/// Runs `cargo clippy` with a merged `clippy.toml` injected via `CLIPPY_CONF_DIR`.
pub fn run_clippy(
    step: &StepSpec,
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> ToolOutcome {
    let conf_dir = match write_merged_clippy_toml(ctx) {
        Ok(dir) => dir,
        Err(err) => return env_error(err.to_string()),
    };
    let spec = build_command_spec(step, ctx, &conf_dir);
    let output = match runner.run(&spec) {
        Ok(output) => output,
        Err(err) => return env_error(err.to_string()),
    };
    classify_output(&output, &ctx.workspace_root)
}

/// Parses JSON compiler messages emitted by `cargo clippy --message-format=json`.
pub fn parse_clippy_output(stdout: &str, workspace_root: &Path) -> ToolOutcome {
    let mut findings = Vec::new();
    for line in stdout.lines() {
        let Some(msg) = parse_cargo_message(line) else {
            continue;
        };
        match handle_message(msg, workspace_root) {
            MessageAction::Add(finding) => findings.push(finding),
            MessageAction::CompilerError(message) => return env_error(message),
            MessageAction::Skip => {}
        }
    }
    ToolOutcome::Findings(findings)
}

fn build_command_spec(step: &StepSpec, ctx: &AdapterContext, conf_dir: &Path) -> CommandSpec {
    let mut spec = CommandSpec::new("cargo")
        .current_dir(&ctx.workspace_root)
        .env("CLIPPY_CONF_DIR", conf_dir.as_os_str())
        .arg("clippy");
    spec = append_base_args(spec, &step.args);
    spec = append_lint_flags(spec);
    for (key, value) in &step.env {
        spec = spec.env(key, value);
    }
    spec
}

fn append_base_args(spec: CommandSpec, step_args: &[String]) -> CommandSpec {
    let spec = if step_args.is_empty() {
        spec.args(DEFAULT_BASE_ARGS)
    } else {
        spec.args(step_args)
    };
    spec.args(["--message-format=json", "--"])
}

fn append_lint_flags(mut spec: CommandSpec) -> CommandSpec {
    for lint in DEFAULT_CLIPPY_LINTS {
        spec = spec.args(["-W".to_owned(), format!("clippy::{lint}")]);
    }
    spec
}

fn classify_output(output: &CommandOutput, workspace_root: &Path) -> ToolOutcome {
    let parsed = parse_clippy_output(&output.stdout, workspace_root);
    let ToolOutcome::Findings(findings) = parsed else {
        return parsed;
    };
    let has_lint_errors = findings
        .iter()
        .any(|finding| finding.severity == Severity::Error);
    if output.exit_code != 0 && !has_lint_errors {
        let fallback = format!("clippy exited with status {}", output.exit_code);
        return env_error(concise_failure_message(output, fallback));
    }
    ToolOutcome::Findings(findings)
}

enum MessageAction {
    Add(Finding),
    CompilerError(String),
    Skip,
}

fn parse_cargo_message(line: &str) -> Option<CargoMessage> {
    let trimmed = line.trim();
    if !trimmed.starts_with('{') {
        return None;
    }
    let msg: CargoMessage = serde_json::from_str(trimmed).ok()?;
    (msg.reason == "compiler-message").then_some(msg)
}

fn handle_message(msg: CargoMessage, workspace_root: &Path) -> MessageAction {
    let Some(diag) = msg.message else {
        return MessageAction::Skip;
    };
    if is_compiler_error(&diag) {
        return MessageAction::CompilerError(format_compiler_error(&diag));
    }
    let Some(finding) = build_finding(&msg.target, &diag, workspace_root) else {
        return MessageAction::Skip;
    };
    MessageAction::Add(finding)
}

fn is_compiler_error(diag: &Diagnostic) -> bool {
    if diag.level != "error" {
        return false;
    }
    match diag.code.as_ref().map(|entry| entry.code.as_str()) {
        Some(code) => !code.starts_with(|ch: char| ch.is_ascii_lowercase()),
        None => true,
    }
}

fn format_compiler_error(diag: &Diagnostic) -> String {
    match diag.code.as_ref() {
        Some(entry) => format!("{}: {}", entry.code, diag.message),
        None => diag.message.clone(),
    }
}

fn build_finding(
    target: &Option<CargoTarget>,
    diag: &Diagnostic,
    workspace_root: &Path,
) -> Option<Finding> {
    let raw_code = diag.code.as_ref()?.code.as_str();
    let rule = raw_code.strip_prefix("clippy::").unwrap_or(raw_code);
    if should_skip_for_target(target, rule) {
        return None;
    }
    let location = extract_location(&diag.spans, workspace_root)?;
    let severity = grade_severity(rule, diag);
    let end_line = compute_end_line(rule, &location, workspace_root);
    Some(Finding {
        tool: TOOL_NAME.to_owned(),
        rule: rule.to_owned(),
        severity,
        kind: FindingKind::Rule,
        location,
        message: diag.message.clone(),
        end_line,
    })
}

fn should_skip_for_target(target: &Option<CargoTarget>, rule: &str) -> bool {
    if !TEST_ONLY_LINTS.contains(&rule) {
        return false;
    }
    let Some(target) = target.as_ref() else {
        return false;
    };
    target
        .kind
        .iter()
        .any(|kind| kind == "test" || kind == "bench")
}

fn extract_location(spans: &[DiagnosticSpan], workspace_root: &Path) -> Option<Location> {
    let span = spans
        .iter()
        .find(|item| item.is_primary)
        .or_else(|| spans.first())?;
    let rel_path = relative_to_workspace(workspace_root, &span.file_name);
    Location::new(rel_path, span.line_start.max(1)).ok()
}

fn grade_severity(rule: &str, diag: &Diagnostic) -> Severity {
    if rule == "too_many_lines" {
        return grade_too_many_lines(&diag.message);
    }
    if ERROR_LINTS.contains(&rule) {
        return Severity::Error;
    }
    if WARN_LINTS.contains(&rule) {
        return Severity::Warning;
    }
    if diag.level == "error" {
        Severity::Error
    } else {
        Severity::Warning
    }
}

fn grade_too_many_lines(message: &str) -> Severity {
    let count = parse_line_count(message).unwrap_or(0);
    if count > TOO_MANY_LINES_ERROR_THRESHOLD {
        Severity::Error
    } else {
        Severity::Warning
    }
}

fn parse_line_count(message: &str) -> Option<usize> {
    for segment in message.rsplit('(') {
        let inner = segment.split(')').next()?;
        if let Some((count, _limit)) = inner.split_once('/')
            && let Ok(value) = count.trim().parse::<usize>()
        {
            return Some(value);
        }
    }
    None
}

fn compute_end_line(rule: &str, location: &Location, workspace_root: &Path) -> Option<usize> {
    if !END_LINE_LINTS.contains(&rule) {
        return None;
    }
    let line = location.line()?;
    let source = fs::read_to_string(workspace_root.join(location.path())).ok()?;
    Some(item_end(&source, line))
}

fn env_error(message: String) -> ToolOutcome {
    ToolOutcome::EnvironmentError {
        tool: TOOL_NAME.to_owned(),
        message,
    }
}

#[derive(Deserialize)]
struct CargoMessage {
    reason: String,
    target: Option<CargoTarget>,
    message: Option<Diagnostic>,
}

#[derive(Deserialize)]
struct CargoTarget {
    #[serde(default)]
    kind: Vec<String>,
}

#[derive(Deserialize)]
struct Diagnostic {
    level: String,
    message: String,
    code: Option<DiagnosticCode>,
    #[serde(default)]
    spans: Vec<DiagnosticSpan>,
}

#[derive(Deserialize)]
struct DiagnosticCode {
    code: String,
}

#[derive(Deserialize)]
struct DiagnosticSpan {
    file_name: String,
    line_start: usize,
    #[serde(default)]
    is_primary: bool,
}
