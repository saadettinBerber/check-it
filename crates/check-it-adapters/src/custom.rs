//! Adapter for custom `argv` and `shell` steps defined in configuration.

use check_it_core::{Finding, FindingKind, Location, Severity, StepKind, StepSpec, ToolOutcome};
use check_it_platform::{CommandOutput, CommandRunner, CommandSpec, normalize_relative_path};

use crate::context::{AdapterContext, concise_failure_message};

/// Executes a custom `argv` or `shell` step and maps its exit code into a `ToolOutcome`.
pub fn run_custom_step(
    step: &StepSpec,
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> ToolOutcome {
    let spec = match build_command_spec(step, ctx) {
        Ok(spec) => spec,
        Err(message) => return env_error(&step.id, message),
    };
    let output = match runner.run(&spec) {
        Ok(output) => output,
        Err(err) => return env_error(&step.id, err.to_string()),
    };
    classify_output(step, &output)
}

fn build_command_spec(step: &StepSpec, ctx: &AdapterContext) -> Result<CommandSpec, String> {
    let mut spec = build_base_command(step)?;
    let cwd = resolve_working_dir(step, ctx);
    spec = spec.current_dir(cwd);
    for (key, value) in &step.env {
        spec = spec.env(key, value);
    }
    Ok(spec)
}

fn build_base_command(step: &StepSpec) -> Result<CommandSpec, String> {
    match &step.kind {
        StepKind::Argv(parts) => build_argv_command(parts, &step.args),
        StepKind::Shell(script) => build_shell_command(script),
        StepKind::Builtin { tool } => {
            Err(format!("unexpected builtin tool in custom step: {tool}"))
        }
    }
}

fn build_argv_command(parts: &[String], extra_args: &[String]) -> Result<CommandSpec, String> {
    let Some((program, rest)) = parts.split_first() else {
        return Err("custom argv step has empty command".to_owned());
    };
    Ok(CommandSpec::new(program).args(rest).args(extra_args))
}

fn build_shell_command(script: &str) -> Result<CommandSpec, String> {
    if script.trim().is_empty() {
        return Err("custom shell step has empty script".to_owned());
    }
    Ok(CommandSpec::shell(script))
}

fn resolve_working_dir(step: &StepSpec, ctx: &AdapterContext) -> std::path::PathBuf {
    match step.working_dir.as_deref() {
        Some(rel) if !rel.trim().is_empty() => ctx.workspace_root.join(rel),
        _ => ctx.workspace_root.clone(),
    }
}

fn classify_output(step: &StepSpec, output: &CommandOutput) -> ToolOutcome {
    if output.exit_code == 0 {
        return ToolOutcome::Findings(Vec::new());
    }
    if output.exit_code == 1 {
        return build_check_failure(step, output);
    }
    let fallback = format!("{} exited with status {}", step.id, output.exit_code);
    env_error(&step.id, concise_failure_message(output, fallback))
}

fn build_check_failure(step: &StepSpec, output: &CommandOutput) -> ToolOutcome {
    let fallback = format!("{} failed with exit code 1", step.id);
    let message = concise_failure_message(output, fallback);
    let location = match build_location(step) {
        Ok(loc) => loc,
        Err(err) => return env_error(&step.id, err.to_string()),
    };
    ToolOutcome::Findings(vec![Finding {
        tool: step.id.clone(),
        rule: step.id.clone(),
        severity: Severity::Error,
        kind: FindingKind::Rule,
        location,
        message,
        end_line: None,
    }])
}

fn build_location(step: &StepSpec) -> Result<Location, check_it_core::CoreError> {
    if let Some(raw_dir) = step.working_dir.as_deref() {
        let normalized = normalize_relative_path(raw_dir);
        if let Ok(location) = Location::file_level(&normalized) {
            return Ok(location);
        }
    }
    Location::file_level(&step.id)
}

fn env_error(tool: &str, message: String) -> ToolOutcome {
    ToolOutcome::EnvironmentError {
        tool: tool.to_owned(),
        message,
    }
}
