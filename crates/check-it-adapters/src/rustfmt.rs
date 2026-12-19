//! Adapter for `cargo fmt --check` output and exit-code mapping.

use std::path::Path;

use check_it_core::{Finding, FindingKind, Location, Severity, StepSpec, ToolOutcome};
use check_it_platform::{CommandOutput, CommandRunner, CommandSpec};

use crate::context::{AdapterContext, concise_failure_message, relative_to_workspace};

const DEFAULT_ARGS: &[&str] = &["fmt", "--all", "--", "--check"];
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
        Err(err) => {
            return env_error(err.to_string());
        }
    };
    classify_output(&output, &ctx.workspace_root)
}

/// Parses `Diff in <path>:<line>:` lines from `rustfmt` output relative to `workspace_root`.
pub fn parse_rustfmt_output(output: &str, workspace_root: &Path) -> Vec<Finding> {
    output
        .lines()
        .filter_map(|line| parse_diff_line(line, workspace_root))
        .collect()
}

fn build_command_spec(step: &StepSpec, ctx: &AdapterContext) -> CommandSpec {
    let mut spec = CommandSpec::new("cargo").current_dir(&ctx.workspace_root);
    if step.args.is_empty() {
        spec = spec.args(DEFAULT_ARGS);
    } else {
        spec = spec.args(&step.args);
    }
    for (key, value) in &step.env {
        spec = spec.env(key, value);
    }
    spec
}

fn classify_output(output: &CommandOutput, workspace_root: &Path) -> ToolOutcome {
    if output.exit_code == 0 {
        return ToolOutcome::Findings(Vec::new());
    }
    if output.exit_code == 1 {
        return handle_diff_exit(output, workspace_root);
    }
    let fallback = format!("rustfmt exited with status {}", output.exit_code);
    env_error(concise_failure_message(output, fallback))
}

fn handle_diff_exit(output: &CommandOutput, workspace_root: &Path) -> ToolOutcome {
    let mut findings = parse_rustfmt_output(&output.stdout, workspace_root);
    if findings.is_empty() {
        findings = parse_rustfmt_output(&output.stderr, workspace_root);
    }
    if findings.is_empty() {
        let fallback = "rustfmt exited with status 1 without diff output".to_owned();
        return env_error(concise_failure_message(output, fallback));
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

fn env_error(message: String) -> ToolOutcome {
    ToolOutcome::EnvironmentError {
        tool: TOOL_NAME.to_owned(),
        message,
    }
}
