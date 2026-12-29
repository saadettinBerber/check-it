//! Adapter for `clean-sensor` JSON analysis on changed Java main classes in Maven projects.

use std::path::Path;

use check_it_core::{
    DiffScope, Finding, FindingKind, Location, PlanStep, Severity, StepSpec, ToolOutcome,
};
use check_it_platform::{CommandOutput, CommandRunner, CommandSpec};
use serde::Deserialize;

use crate::context::{
    AdapterContext, apply_step_env, concise_failure_message, env_error, relative_to_workspace,
};
use crate::java_ast::{class_name_from_path, dedup_push, is_java_source, is_java_test_source};

const TOOL_NAME: &str = "clean-sensor";
const EXPECTED_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Deserialize)]
struct CleanSensorPayload {
    schema_version: u32,
    #[serde(default)]
    #[allow(dead_code)]
    checked_files: usize,
    #[serde(default)]
    #[allow(dead_code)]
    checked_methods: usize,
    #[serde(default)]
    #[allow(dead_code)]
    exit_code: Option<i32>,
    findings: Vec<RawCleanSensorFinding>,
    #[serde(default)]
    #[allow(dead_code)]
    suppressed: Vec<serde_json::Value>,
    #[serde(default)]
    #[allow(dead_code)]
    unneeded_suppressions: Vec<serde_json::Value>,
    #[serde(default)]
    #[allow(dead_code)]
    invalid_suppressions: Vec<serde_json::Value>,
    #[serde(default)]
    #[allow(dead_code)]
    errors: Vec<CleanSensorError>,
}

#[derive(Debug, Deserialize)]
struct CleanSensorError {
    #[allow(dead_code)]
    file: String,
    #[allow(dead_code)]
    message: String,
}

#[derive(Debug, Deserialize)]
struct RawCleanSensorFinding {
    rule: String,
    severity: String,
    lens: String,
    file: String,
    line: usize,
    class: String,
    #[serde(default)]
    method: Option<String>,
    message: String,
}

/// Runs `clean-sensor --json` against changed Java main classes in Maven projects.
///
/// Mirrors `law-of-demeter` Maven scoping: skips when `pom.xml` is absent or when the diff scope
/// contains no Java main source files. Returns `ToolOutcome::ScopedFindings` so class-level
/// findings (such as `threshold_compression`) are preserved even in `ChangedLines` mode.
pub fn run_clean_sensor(
    plan_step: &PlanStep,
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> ToolOutcome {
    match execute_clean_sensor(plan_step, ctx, runner) {
        Ok(findings) => ToolOutcome::ScopedFindings(findings),
        Err(outcome) => outcome,
    }
}

fn execute_clean_sensor(
    plan_step: &PlanStep,
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> Result<Vec<Finding>, ToolOutcome> {
    if !ctx.workspace_root.join("pom.xml").is_file() {
        return Ok(Vec::new());
    }
    let main_files = collect_main_java_files(ctx.diff_scope.as_ref());
    if main_files.is_empty() {
        return Ok(Vec::new());
    }
    let targets = dedup_push(main_files.iter().map(|file| class_name_from_path(file)));
    if targets.is_empty() {
        return Ok(Vec::new());
    }
    let spec = build_command(&plan_step.step, &ctx.workspace_root, &targets);
    let output = runner
        .run(&spec)
        .map_err(|err| env_error(TOOL_NAME, err.to_string()))?;
    classify_output(&output, &ctx.workspace_root)
}

fn collect_main_java_files(scope: Option<&DiffScope>) -> Vec<String> {
    scope
        .into_iter()
        .flat_map(DiffScope::iter)
        .filter(|(path, _)| is_java_source(path) && !is_java_test_source(path))
        .map(|(path, _)| path.to_owned())
        .collect()
}

fn build_command(step: &StepSpec, workspace_root: &Path, targets: &[String]) -> CommandSpec {
    let mut spec = CommandSpec::new(TOOL_NAME)
        .current_dir(workspace_root)
        .arg("--json");
    for target in targets {
        spec = spec.args(["--only", target.as_str()]);
    }
    apply_step_env(spec, step)
}

fn classify_output(
    output: &CommandOutput,
    workspace_root: &Path,
) -> Result<Vec<Finding>, ToolOutcome> {
    if matches!(output.exit_code, 0 | 1) {
        return parse_payload(&output.stdout, workspace_root);
    }
    let fallback = format!("clean-sensor exited with status {}", output.exit_code);
    Err(env_error(
        TOOL_NAME,
        concise_failure_message(output, fallback),
    ))
}

fn parse_payload(stdout: &str, workspace_root: &Path) -> Result<Vec<Finding>, ToolOutcome> {
    let payload: CleanSensorPayload = serde_json::from_str(stdout)
        .map_err(|err| env_error(TOOL_NAME, format!("invalid clean-sensor JSON: {err}")))?;
    if payload.schema_version != EXPECTED_SCHEMA_VERSION {
        return Err(env_error(
            TOOL_NAME,
            format!(
                "unsupported clean-sensor schema_version: expected {EXPECTED_SCHEMA_VERSION}, got {}",
                payload.schema_version
            ),
        ));
    }
    payload
        .findings
        .into_iter()
        .map(|item| map_finding(item, workspace_root))
        .collect()
}

fn map_finding(item: RawCleanSensorFinding, workspace_root: &Path) -> Result<Finding, ToolOutcome> {
    let severity = parse_severity(&item.severity)?;
    let location = Location::new(
        relative_to_workspace(workspace_root, &item.file),
        item.line.max(1),
    )
    .map_err(|err| {
        env_error(
            TOOL_NAME,
            format!("invalid finding path '{}': {err}", item.file),
        )
    })?;
    let subject = format_subject(&item.class, item.method.as_deref());
    Ok(Finding {
        tool: TOOL_NAME.to_owned(),
        rule: item.rule,
        severity,
        kind: FindingKind::Rule,
        location,
        message: format!("[{}] {subject} — {}", item.lens, item.message),
        end_line: None,
    })
}

fn parse_severity(raw: &str) -> Result<Severity, ToolOutcome> {
    match raw {
        "error" => Ok(Severity::Error),
        "warning" => Ok(Severity::Warning),
        other => Err(env_error(
            TOOL_NAME,
            format!("unsupported clean-sensor severity: {other}"),
        )),
    }
}

fn format_subject(class_name: &str, method_name: Option<&str>) -> String {
    match method_name.map(str::trim).filter(|name| !name.is_empty()) {
        Some(method) => format!("{class_name}#{method}"),
        None => class_name.to_owned(),
    }
}
