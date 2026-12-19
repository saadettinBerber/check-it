//! Adapter for `law-of-demeter` Maven classpath preparation and violation parsing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use check_it_core::{
    DiffScope, Finding, FindingKind, Location, PlanStep, ScopeMode, Severity, StepSpec, ToolOutcome,
};
use check_it_platform::{CommandOutput, CommandRunner, CommandSpec};

use crate::checkstyle::resolve_checkstyle_jar;
use crate::context::{
    AdapterContext, apply_step_env, concise_failure_message, env_error, relative_to_workspace,
};
use crate::java_ast::{
    AstRequest, MethodRange, changed_method_ranges, class_name_from_path, is_java_source,
    is_java_test_source, lod_targets, run_checkstyle_ast_in,
};

const TOOL_NAME: &str = "law-of-demeter";
const CLASSPATH_FILE: &str = "target/classpath.txt";
const MVN_ARGS: &[&str] = &[
    "-q",
    "test-compile",
    "dependency:build-classpath",
    "-Dmdep.outputFile=target/classpath.txt",
];

/// Runs `law-of-demeter` against changed Java main methods in Maven projects.
pub fn run_law_of_demeter(
    plan_step: &PlanStep,
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> ToolOutcome {
    match execute_lod(plan_step, ctx, runner) {
        Ok(findings) => ToolOutcome::ScopedFindings(findings),
        Err(outcome) => outcome,
    }
}

fn execute_lod(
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
    let target_req = TargetRequest {
        plan_step,
        ctx,
        main_files: &main_files,
    };
    let targets = resolve_targets(&target_req, runner)?;
    if targets.is_empty() {
        return Ok(Vec::new());
    }
    ensure_classpath(ctx, &plan_step.step, runner)?;
    let lod_cmd = build_lod_command(&plan_step.step, &ctx.workspace_root, &targets);
    run_lod_command(&lod_cmd, &ctx.workspace_root, runner)
}

struct TargetRequest<'a> {
    plan_step: &'a PlanStep,
    ctx: &'a AdapterContext,
    main_files: &'a [String],
}

fn collect_main_java_files(scope: Option<&DiffScope>) -> Vec<String> {
    scope
        .into_iter()
        .flat_map(DiffScope::iter)
        .filter(|(path, _)| is_java_source(path) && !is_java_test_source(path))
        .map(|(path, _)| path.to_owned())
        .collect()
}

fn resolve_targets(
    req: &TargetRequest<'_>,
    runner: &dyn CommandRunner,
) -> Result<Vec<String>, ToolOutcome> {
    if req.plan_step.scope_mode == ScopeMode::WholeFile {
        return Ok(whole_file_targets(req.main_files));
    }
    let jar_path = resolve_checkstyle_jar(req.ctx, &req.plan_step.step.env)
        .map_err(|outcome| retag_env_error(outcome, TOOL_NAME))?;
    let ast_req = AstRequest {
        jar_path: &jar_path,
        cwd: Some(&req.ctx.workspace_root),
        step_env: Some(&req.plan_step.step.env),
    };
    let ranges_by_file = run_checkstyle_ast_in(&ast_req, req.main_files, runner)
        .map_err(|msg| env_error(TOOL_NAME, msg))?;
    let changed = filter_changed_ranges(req.ctx.diff_scope.as_ref(), ranges_by_file);
    Ok(lod_targets(&changed, ScopeMode::ChangedLines))
}

fn whole_file_targets(files: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut targets = Vec::new();
    for file in files {
        let name = class_name_from_path(file);
        if seen.insert(name.clone()) {
            targets.push(name);
        }
    }
    targets
}

fn filter_changed_ranges(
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

fn ensure_classpath(
    ctx: &AdapterContext,
    step: &StepSpec,
    runner: &dyn CommandRunner,
) -> Result<(), ToolOutcome> {
    if ctx.workspace_root.join(CLASSPATH_FILE).is_file() {
        return Ok(());
    }
    let spec = apply_step_env(
        CommandSpec::new("mvn")
            .current_dir(&ctx.workspace_root)
            .args(MVN_ARGS),
        step,
    );
    let output = runner
        .run(&spec)
        .map_err(|err| env_error(TOOL_NAME, format!("classpath preparation failed: {err}")))?;
    if output.exit_code != 0 {
        let fallback = format!("mvn exited with status {}", output.exit_code);
        return Err(env_error(
            TOOL_NAME,
            concise_failure_message(&output, fallback),
        ));
    }
    Ok(())
}

fn run_lod_command(
    spec: &CommandSpec,
    workspace_root: &Path,
    runner: &dyn CommandRunner,
) -> Result<Vec<Finding>, ToolOutcome> {
    let output = runner
        .run(spec)
        .map_err(|err| env_error(TOOL_NAME, err.to_string()))?;
    classify_lod_output(&output, workspace_root)
}

fn build_lod_command(step: &StepSpec, workspace_root: &Path, targets: &[String]) -> CommandSpec {
    let mut spec = CommandSpec::new(TOOL_NAME).current_dir(workspace_root);
    for target in targets {
        spec = spec.args(["--only", target.as_str()]);
    }
    apply_step_env(spec, step)
}

fn classify_lod_output(
    output: &CommandOutput,
    workspace_root: &Path,
) -> Result<Vec<Finding>, ToolOutcome> {
    if output.exit_code == 0 {
        return Ok(Vec::new());
    }
    if output.exit_code == 1 {
        return Ok(parse_violations(&output.stdout, workspace_root));
    }
    let fallback = format!("law-of-demeter exited with status {}", output.exit_code);
    Err(env_error(
        TOOL_NAME,
        concise_failure_message(output, fallback),
    ))
}

fn parse_violations(stdout: &str, workspace_root: &Path) -> Vec<Finding> {
    let mut findings = Vec::new();
    for line in stdout.lines() {
        if line.trim() == "Summary:" {
            break;
        }
        if let Some(finding) = parse_violation_line(line, workspace_root) {
            findings.push(finding);
        }
    }
    findings
}

fn parse_violation_line(line: &str, workspace_root: &Path) -> Option<Finding> {
    let fields = split_violation_fields(line)?;
    let (raw_path, line_num) = split_path_and_line(fields[0])?;
    let location = Location::new(relative_to_workspace(workspace_root, raw_path), line_num).ok()?;
    let detail = fields[3..].join("  ");
    Some(Finding {
        tool: TOOL_NAME.to_owned(),
        rule: TOOL_NAME.to_owned(),
        severity: Severity::Error,
        kind: FindingKind::Rule,
        location,
        message: format!("{}  {}  {detail}", fields[1], fields[2]),
        end_line: None,
    })
}

fn split_violation_fields(line: &str) -> Option<Vec<&str>> {
    let fields: Vec<&str> = line
        .split("  ")
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    (fields.len() >= 4 && fields[3].starts_with("Violation:")).then_some(fields)
}

fn split_path_and_line(text: &str) -> Option<(&str, usize)> {
    let (path, line_str) = text.rsplit_once(':')?;
    let line_num = line_str.parse::<usize>().ok().filter(|value| *value > 0)?;
    Some((path, line_num))
}

fn retag_env_error(outcome: ToolOutcome, tool: &str) -> ToolOutcome {
    match outcome {
        ToolOutcome::EnvironmentError { message, .. } => env_error(tool, message),
        other => other,
    }
}
