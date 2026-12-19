//! Adapter for `cargo fmt` checking, formatting, and output parsing.

use std::path::Path;

use check_it_core::{Finding, FindingKind, FormatMode, Location, Severity, StepSpec, ToolOutcome};
use check_it_platform::{CommandOutput, CommandRunner, CommandSpec};

use crate::context::{
    AdapterContext, apply_step_env, concise_failure_message, env_error, relative_to_workspace,
};

const DEFAULT_CHECK_ARGS: &[&str] = &["fmt", "--all", "--", "--check"];
const DEFAULT_APPLY_ARGS: &[&str] = &["fmt", "--all"];
const DIFF_PREFIX: &str = "Diff in ";
const FORMAT_HINT: &str = "check-it --format";
const TOOL_NAME: &str = "rustfmt";

/// Executes `cargo fmt` via `runner` and maps its exit code into a `ToolOutcome`.
pub fn run_rustfmt(
    step: &StepSpec,
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> ToolOutcome {
    let spec = build_command_spec(step, ctx);
    let output = match runner.run(&spec) {
        Ok(output) => output,
        Err(err) => return env_error(TOOL_NAME, err.to_string()),
    };
    match ctx.format_mode {
        FormatMode::CheckOnly => classify_check_output(&output, &ctx.workspace_root),
        FormatMode::Apply => classify_apply_output(&output),
    }
}

/// Parses `Diff in <path>:<line>:` lines from `rustfmt` output relative to `workspace_root`.
pub fn parse_rustfmt_output(output: &str, workspace_root: &Path) -> Vec<Finding> {
    output
        .lines()
        .filter_map(|line| parse_diff_line(line, workspace_root))
        .collect()
}

fn build_command_spec(step: &StepSpec, ctx: &AdapterContext) -> CommandSpec {
    let args = resolve_args(&step.args, ctx.format_mode);
    let spec = CommandSpec::new("cargo")
        .current_dir(&ctx.workspace_root)
        .args(args);
    apply_step_env(spec, step)
}

fn resolve_args(step_args: &[String], mode: FormatMode) -> Vec<String> {
    match (step_args.is_empty(), mode) {
        (true, FormatMode::CheckOnly) => owned_args(DEFAULT_CHECK_ARGS),
        (true, FormatMode::Apply) => owned_args(DEFAULT_APPLY_ARGS),
        (false, FormatMode::CheckOnly) => step_args.to_vec(),
        (false, FormatMode::Apply) => strip_check_flag(step_args),
    }
}

fn owned_args(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

fn strip_check_flag(step_args: &[String]) -> Vec<String> {
    let mut args: Vec<String> = step_args
        .iter()
        .filter(|arg| arg.as_str() != "--check")
        .cloned()
        .collect();
    if args.last().map(String::as_str) == Some("--") {
        args.pop();
    }
    args
}

fn classify_check_output(output: &CommandOutput, workspace_root: &Path) -> ToolOutcome {
    if output.exit_code == 0 {
        return ToolOutcome::Findings(Vec::new());
    }
    if output.exit_code == 1 {
        return handle_diff_exit(output, workspace_root);
    }
    exit_status_error(output)
}

fn classify_apply_output(output: &CommandOutput) -> ToolOutcome {
    if output.exit_code == 0 {
        return ToolOutcome::Findings(Vec::new());
    }
    exit_status_error(output)
}

fn exit_status_error(output: &CommandOutput) -> ToolOutcome {
    let fallback = format!("rustfmt exited with status {}", output.exit_code);
    env_error(TOOL_NAME, concise_failure_message(output, fallback))
}

fn handle_diff_exit(output: &CommandOutput, workspace_root: &Path) -> ToolOutcome {
    let mut findings = parse_rustfmt_output(&output.stdout, workspace_root);
    if findings.is_empty() {
        findings = parse_rustfmt_output(&output.stderr, workspace_root);
    }
    if findings.is_empty() {
        let fallback = "rustfmt exited with status 1 without diff output".to_owned();
        return env_error(TOOL_NAME, concise_failure_message(output, fallback));
    }
    ToolOutcome::Findings(findings)
}

fn parse_diff_line(line: &str, workspace_root: &Path) -> Option<Finding> {
    let body = line.trim().strip_prefix(DIFF_PREFIX)?;
    let trimmed = body.strip_suffix(':').unwrap_or(body).trim();
    let (raw_path, line_str) = trimmed.rsplit_once(':')?;
    let line_number = line_str.trim().parse::<usize>().ok()?;
    let rel_path = relative_to_workspace(workspace_root, raw_path);
    let location = Location::new(rel_path, line_number).ok()?;
    Some(Finding {
        tool: TOOL_NAME.to_owned(),
        rule: TOOL_NAME.to_owned(),
        severity: Severity::Error,
        kind: FindingKind::Format,
        location,
        message: FORMAT_HINT.to_owned(),
        end_line: None,
    })
}
