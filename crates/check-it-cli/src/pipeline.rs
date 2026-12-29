//! End-to-end orchestration following the check-it execution lifecycle.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use check_it_adapters::{AdapterContext, execute_plan, run_format_pass};
use check_it_config::{LayerPaths, RepoPaths, load_layers};
use check_it_core::{
    ConfigLayer, DiffScope, EffectiveConfig, ExecutionPlan, ExitOutcome, Finding, FormatMode,
    OutputMode, PlanStep, Report, RunOptions, ScopeMode, ShadowRule, StepKind, ToolOutcome,
    apply_shadow_rules, build_plan, build_report, collapse_format_findings, deduplicate_findings,
    filter_findings_by_scope, merge_layers,
};
use check_it_git::{GitInspector, GitRepoInfo};
use check_it_platform::{PlatformDirs, SystemCommandRunner};

use crate::cli::{CliCommand, CliRequest};
use crate::doctor_cmd::run_doctor_command;
use crate::log_store::{
    cargo_target_dir_override, prune_old_logs, resolve_log_dir, write_warning_log,
};
use crate::preflight::{group_steps, verify_required_tools};
use crate::render::{render_json_no_changes, render_json_report, render_no_changes, render_report};

const FINAL_FLOW: &str = "final";
const DEFAULT_SINCE: &str = "HEAD";

/// Outcome returned by the pipeline before writing to OS streams.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: u8,
}

/// Runs the full CLI pipeline for `request` without touching process exit directly.
pub fn execute_request(request: &CliRequest) -> PipelineOutput {
    match run_inner(request) {
        Ok(output) => output,
        Err(message) => error_output(message),
    }
}

struct PreparedRun {
    project_root: PathBuf,
    dirs: PlatformDirs,
    repo: Option<GitRepoInfo>,
    effective: EffectiveConfig,
    plan: ExecutionPlan,
}

struct RunTarget<'a> {
    cwd: &'a Path,
    since: &'a str,
    diff_base: Option<&'a str>,
}

struct ResolvedTarget {
    since: String,
    diff_base: Option<String>,
}

fn run_inner(request: &CliRequest) -> Result<PipelineOutput, String> {
    if let CliCommand::Doctor(options) = request.command {
        return run_doctor_command(request, options);
    }
    let cwd = resolve_cwd(request)?;
    let prepared = prepare_run(&cwd, request)?;
    verify_required_tools(&prepared.plan).map_err(|err| err.to_string())?;
    let log_dir = resolve_run_log_dir(&prepared);
    prune_old_logs(&log_dir)?;
    let resolved = resolve_target(&cwd, request)?;
    let target = RunTarget {
        cwd: &cwd,
        since: &resolved.since,
        diff_base: resolved.diff_base.as_deref(),
    };
    let diff_scope = resolve_and_optionally_format(&prepared, &target)?;
    if is_empty_scope(diff_scope.as_ref()) {
        let out = if request.json {
            render_json_no_changes()
        } else {
            render_no_changes()
        };
        return Ok(clean_output(out));
    }
    let report = execute_prepared(&prepared, diff_scope.as_ref(), target.diff_base);
    report_output(&report, &log_dir, request.json)
}

fn resolve_run_log_dir(prepared: &PreparedRun) -> PathBuf {
    resolve_log_dir(
        &prepared.project_root,
        prepared.repo.as_ref().map(|info| info.git_dir.as_path()),
        &prepared.dirs.temp_dir,
    )
}

fn resolve_target(cwd: &Path, request: &CliRequest) -> Result<ResolvedTarget, String> {
    if request.flow_name == FINAL_FLOW {
        return resolve_final_target(cwd, request);
    }
    let since = request.since.as_deref().unwrap_or(DEFAULT_SINCE).to_owned();
    Ok(ResolvedTarget {
        since,
        diff_base: None,
    })
}

fn resolve_final_target(cwd: &Path, request: &CliRequest) -> Result<ResolvedTarget, String> {
    let inspector = GitInspector::system();
    let repo = inspector.repo_info(cwd).map_err(|err| err.to_string())?;
    if let Some(base) = request.base_branch.as_deref() {
        return resolved_base_target(&inspector, &repo.worktree_root, Some(base));
    }
    if let Some(rev) = request.since.as_deref() {
        return Ok(ResolvedTarget {
            since: rev.to_owned(),
            diff_base: Some(rev.to_owned()),
        });
    }
    resolved_base_target(&inspector, &repo.worktree_root, None)
}

fn resolved_base_target(
    inspector: &GitInspector<'_>,
    worktree_root: &Path,
    explicit: Option<&str>,
) -> Result<ResolvedTarget, String> {
    let resolved = inspector
        .resolve_base_branch(worktree_root, explicit)
        .map_err(|err| err.to_string())?;
    Ok(ResolvedTarget {
        since: resolved.sha.clone(),
        diff_base: Some(resolved.sha),
    })
}

fn resolve_and_optionally_format(
    prepared: &PreparedRun,
    target: &RunTarget<'_>,
) -> Result<Option<DiffScope>, String> {
    let initial = resolve_diff_scope(&prepared.plan, target.cwd, target.since)?;
    if is_empty_scope(initial.as_ref()) || prepared.plan.format_mode != FormatMode::Apply {
        return Ok(initial);
    }
    let fmt_ctx = build_adapter_context(prepared, initial.as_ref(), target.diff_base);
    let outcomes = run_format_pass(&prepared.plan, &fmt_ctx, &SystemCommandRunner);
    fail_on_env_errors(&outcomes)?;
    resolve_diff_scope(&prepared.plan, target.cwd, target.since)
}

fn is_empty_scope(scope: Option<&DiffScope>) -> bool {
    matches!(scope, Some(diff) if diff.file_count() == 0)
}

fn fail_on_env_errors(outcomes: &[ToolOutcome]) -> Result<(), String> {
    let errors: Vec<String> = outcomes
        .iter()
        .filter_map(|outcome| match outcome {
            ToolOutcome::EnvironmentError { tool, message } => Some(format!("{tool}: {message}")),
            ToolOutcome::Findings(_) | ToolOutcome::ScopedFindings(_) => None,
        })
        .collect();
    if errors.is_empty() {
        return Ok(());
    }
    Err(errors.join("\n"))
}

fn execute_prepared(
    prepared: &PreparedRun,
    diff_scope: Option<&DiffScope>,
    diff_base: Option<&str>,
) -> Report {
    let mut ctx = build_adapter_context(prepared, diff_scope, diff_base);
    ctx.format_mode = FormatMode::CheckOnly;
    let run_input = RunInput {
        plan: &prepared.plan,
        ctx: &ctx,
        shadow_rules: &prepared.effective.shadow_rules,
        diff_scope,
    };
    run_and_report(&run_input)
}

fn prepare_run(cwd: &Path, request: &CliRequest) -> Result<PreparedRun, String> {
    let dirs = resolve_platform_dirs(request);
    let repo = GitInspector::system().repo_info(cwd).ok();
    let project_root = project_root_for(cwd, repo.as_ref());
    let layers = load_config_layers(&dirs, &project_root, repo.as_ref())?;
    let effective = merge_layers(&layers).map_err(|err| err.to_string())?;
    let plan = build_execution_plan(&effective, request)?;
    Ok(PreparedRun {
        project_root,
        dirs,
        repo,
        effective,
        plan,
    })
}

pub(crate) fn resolve_cwd(request: &CliRequest) -> Result<PathBuf, String> {
    match request.cwd.as_deref() {
        Some(path) => Ok(path.to_path_buf()),
        None => std::env::current_dir().map_err(|err| format!("failed to read cwd: {err}")),
    }
}

pub(crate) fn resolve_platform_dirs(request: &CliRequest) -> PlatformDirs {
    let mut dirs = PlatformDirs::detect();
    if let Some(config_dir) = request.config_dir.as_deref() {
        dirs.config_dir = config_dir.to_path_buf();
    }
    dirs
}

pub(crate) fn project_root_for(cwd: &Path, repo: Option<&GitRepoInfo>) -> PathBuf {
    repo.map(|info| info.worktree_root.clone())
        .unwrap_or_else(|| cwd.to_path_buf())
}

pub(crate) fn layer_paths_for(
    dirs: &PlatformDirs,
    project_root: &Path,
    repo: Option<&GitRepoInfo>,
) -> LayerPaths {
    let repo_paths = RepoPaths {
        project_root: project_root.to_path_buf(),
        git_dir: repo.map(|info| info.git_dir.clone()),
        worktree_root: repo.map(|info| info.worktree_root.clone()),
    };
    LayerPaths::from_platform(dirs, repo_paths)
}

pub(crate) fn load_config_layers(
    dirs: &PlatformDirs,
    project_root: &Path,
    repo: Option<&GitRepoInfo>,
) -> Result<Vec<ConfigLayer>, String> {
    let paths = layer_paths_for(dirs, project_root, repo);
    load_layers(&paths, dirs.os).map_err(|err| err.to_string())
}

fn build_execution_plan(
    effective: &EffectiveConfig,
    request: &CliRequest,
) -> Result<ExecutionPlan, String> {
    let output_mode = effective_output_mode(effective, request.output_mode);
    let scope_mode = if request.flow_name == FINAL_FLOW {
        ScopeMode::WholeFile
    } else {
        request.scope_mode
    };
    let options = RunOptions {
        flow_name: request.flow_name.clone(),
        scope_mode,
        output_mode,
        format_mode: request.format_mode,
        max_body: request.max_body,
    };
    build_plan(effective, &options).map_err(|err| err.to_string())
}

fn effective_output_mode(effective: &EffectiveConfig, cli_mode: OutputMode) -> OutputMode {
    if effective.strict || cli_mode == OutputMode::Strict {
        OutputMode::Strict
    } else {
        OutputMode::Default
    }
}

fn resolve_diff_scope(
    plan: &ExecutionPlan,
    cwd: &Path,
    since: &str,
) -> Result<Option<DiffScope>, String> {
    if !plan.diff_scoped {
        return Ok(None);
    }
    let inspector = GitInspector::system();
    let repo = inspector.repo_info(cwd).map_err(|err| err.to_string())?;
    let scope = inspector
        .diff_scope(&repo.worktree_root, since)
        .map_err(|err| err.to_string())?;
    Ok(Some(scope))
}

fn build_adapter_context(
    prepared: &PreparedRun,
    diff_scope: Option<&DiffScope>,
    diff_base: Option<&str>,
) -> AdapterContext {
    let mut ctx = AdapterContext::new(
        prepared.project_root.clone(),
        prepared.dirs.temp_dir.clone(),
        prepared.dirs.data_dir.clone(),
    );
    ctx.target_dir = resolve_target_dir(&prepared.project_root);
    ctx.git_dir = prepared.repo.as_ref().map(|info| info.git_dir.clone());
    ctx.diff_scope = diff_scope.cloned();
    ctx.diff_base = diff_base.map(str::to_owned);
    ctx.format_mode = prepared.plan.format_mode;
    ctx.max_body = prepared.plan.max_body;
    ctx
}

fn resolve_target_dir(workspace_root: &Path) -> Option<PathBuf> {
    if let Some(override_dir) = cargo_target_dir_override(workspace_root) {
        return Some(override_dir);
    }
    let default_target = workspace_root.join("target");
    default_target.is_dir().then_some(default_target)
}

struct RunInput<'a> {
    plan: &'a ExecutionPlan,
    ctx: &'a AdapterContext,
    shadow_rules: &'a [ShadowRule],
    diff_scope: Option<&'a DiffScope>,
}

fn run_and_report(input: &RunInput<'_>) -> Report {
    let outcomes = execute_plan(input.plan, input.ctx, &SystemCommandRunner);
    let steps = flatten_steps(input.plan);
    let (findings, env_errors) = collect_processed_outcomes(&steps, &outcomes, input.diff_scope);
    let processed = finalize_findings(&findings, input.shadow_rules);
    let checked_files = count_checked_files(input.diff_scope, &processed);
    let mut combined = vec![ToolOutcome::Findings(processed)];
    combined.extend(env_errors);
    build_report(&combined, checked_files, input.plan.output_mode)
}

fn flatten_steps(plan: &ExecutionPlan) -> Vec<&PlanStep> {
    plan.groups.iter().flat_map(group_steps).collect()
}

fn collect_processed_outcomes(
    steps: &[&PlanStep],
    outcomes: &[ToolOutcome],
    diff_scope: Option<&DiffScope>,
) -> (Vec<Finding>, Vec<ToolOutcome>) {
    let mut findings = Vec::new();
    let mut env_errors = Vec::new();
    for (step, outcome) in steps.iter().zip(outcomes.iter()) {
        match outcome {
            ToolOutcome::Findings(items) => {
                findings.extend(filter_step_findings(step, items, diff_scope));
            }
            ToolOutcome::ScopedFindings(items) => findings.extend(items.iter().cloned()),
            ToolOutcome::EnvironmentError { .. } => env_errors.push(outcome.clone()),
        }
    }
    (findings, env_errors)
}

fn filter_step_findings(
    plan_step: &PlanStep,
    items: &[Finding],
    diff_scope: Option<&DiffScope>,
) -> Vec<Finding> {
    let Some(scope) = diff_scope else {
        return items.to_vec();
    };
    match plan_step.step.kind {
        StepKind::Builtin { .. } => filter_findings_by_scope(items, scope, plan_step.scope_mode),
        StepKind::Argv(_) | StepKind::Shell(_) => items.to_vec(),
    }
}

fn finalize_findings(findings: &[Finding], shadow_rules: &[ShadowRule]) -> Vec<Finding> {
    let deduped = deduplicate_findings(findings);
    let shadowed = apply_shadow_rules(&deduped, shadow_rules);
    collapse_format_findings(&shadowed)
}

fn count_checked_files(diff_scope: Option<&DiffScope>, findings: &[Finding]) -> usize {
    if let Some(scope) = diff_scope {
        return scope.file_count();
    }
    let unique: BTreeSet<&str> = findings
        .iter()
        .map(|finding| finding.location.path())
        .collect();
    unique.len()
}

fn report_output(report: &Report, log_dir: &Path, json: bool) -> Result<PipelineOutput, String> {
    if report.exit_outcome == ExitOutcome::EnvironmentError {
        return Ok(error_output(report.environment_errors.join("\n")));
    }
    let log_path = maybe_write_warning_log(report, log_dir)?;
    let stdout = if json {
        render_json_report(report, log_path.as_deref())
    } else {
        render_report(report, log_path.as_deref())
    };
    Ok(PipelineOutput {
        stdout,
        stderr: String::new(),
        exit_code: report.exit_outcome.code(),
    })
}

fn maybe_write_warning_log(report: &Report, log_dir: &Path) -> Result<Option<PathBuf>, String> {
    if report.strict || report.log_warnings.is_empty() {
        return Ok(None);
    }
    write_warning_log(log_dir, &report.log_warnings).map(Some)
}

fn clean_output(stdout: String) -> PipelineOutput {
    PipelineOutput {
        stdout,
        stderr: String::new(),
        exit_code: ExitOutcome::Clean.code(),
    }
}

fn error_output(message: String) -> PipelineOutput {
    let stderr = if message.ends_with('\n') {
        message
    } else {
        format!("{message}\n")
    };
    PipelineOutput {
        stdout: String::new(),
        stderr,
        exit_code: ExitOutcome::EnvironmentError.code(),
    }
}
