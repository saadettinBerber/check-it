//! Adapter for `cargo-mutants` differential mutation testing.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use check_it_core::{
    DiffScope, FileDiff, Finding, FindingKind, Location, PlanStep, Severity, StepSpec, ToolOutcome,
};
use check_it_platform::{CommandOutput, CommandRunner, CommandSpec, normalize_relative_path};

use crate::context::{
    AdapterContext, apply_step_env, concise_failure_message, env_error, relative_to_workspace,
    resolve_check_it_dir,
};

const TOOL_NAME: &str = "cargo-mutants";
const LOG_FILE: &str = "rust-final.log";
const DEFAULT_BASE: &str = "HEAD";
static DIFF_SEQ: AtomicU64 = AtomicU64::new(0);

struct MutantsCtx<'a> {
    step: &'a StepSpec,
    ctx: &'a AdapterContext,
    check_it_dir: &'a Path,
}

/// Runs baseline workspace tests and `cargo mutants` against changed Rust files.
pub fn run_cargo_mutants(
    plan_step: &PlanStep,
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> ToolOutcome {
    match execute_mutants(&plan_step.step, ctx, runner) {
        Ok(findings) => ToolOutcome::ScopedFindings(findings),
        Err(outcome) => outcome,
    }
}

fn execute_mutants(
    step: &StepSpec,
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> Result<Vec<Finding>, ToolOutcome> {
    let check_it_dir = resolve_check_it_dir(ctx);
    let run = MutantsCtx {
        step,
        ctx,
        check_it_dir: &check_it_dir,
    };
    run_baseline_tests(&run, runner)?;
    let combined_diff = build_combined_diff(&run, runner)?;
    if combined_diff.trim().is_empty() {
        return Ok(Vec::new());
    }
    let diff_guard = write_temp_diff(&check_it_dir, &combined_diff)?;
    clean_stale_mutants_out(&check_it_dir)?;
    run_mutants_command(&run, &diff_guard.path, runner)?;
    read_missed_findings(&check_it_dir, &ctx.workspace_root)
}

fn run_baseline_tests(run: &MutantsCtx<'_>, runner: &dyn CommandRunner) -> Result<(), ToolOutcome> {
    let spec = apply_step_env(
        CommandSpec::new("cargo")
            .current_dir(&run.ctx.workspace_root)
            .args(["test", "--workspace"]),
        run.step,
    );
    let output = run_logged(&spec, run.check_it_dir, runner)?;
    if output.exit_code != 0 {
        let fallback = format!(
            "cargo test --workspace exited with status {}",
            output.exit_code
        );
        return Err(logged_failure(run.check_it_dir, &output, fallback));
    }
    Ok(())
}

fn build_combined_diff(
    run: &MutantsCtx<'_>,
    runner: &dyn CommandRunner,
) -> Result<String, ToolOutcome> {
    let tracked = run_tracked_git_diff(run, runner)?;
    let untracked = build_untracked_rust_diff(
        run.ctx.diff_scope.as_ref(),
        &run.ctx.workspace_root,
        &tracked,
    );
    Ok(join_diffs(&tracked, &untracked))
}

fn run_tracked_git_diff(
    run: &MutantsCtx<'_>,
    runner: &dyn CommandRunner,
) -> Result<String, ToolOutcome> {
    let spec = build_git_diff_command(run);
    let output = run_logged(&spec, run.check_it_dir, runner)?;
    if output.exit_code != 0 {
        let fallback = format!("git diff exited with status {}", output.exit_code);
        return Err(logged_failure(run.check_it_dir, &output, fallback));
    }
    Ok(output.stdout)
}

fn build_git_diff_command(run: &MutantsCtx<'_>) -> CommandSpec {
    let base = run.ctx.diff_base.as_deref().unwrap_or(DEFAULT_BASE);
    let args = [
        "diff",
        "--relative",
        "--no-renames",
        "--diff-filter=d",
        base,
        "--",
        "*.rs",
    ];
    apply_step_env(
        CommandSpec::new("git")
            .current_dir(&run.ctx.workspace_root)
            .args(args),
        run.step,
    )
}

fn build_untracked_rust_diff(
    scope: Option<&DiffScope>,
    workspace_root: &Path,
    tracked_diff: &str,
) -> String {
    let mut out = String::new();
    for (path, diff) in scope.into_iter().flat_map(DiffScope::iter) {
        if !matches!(diff, FileDiff::WholeFile) || !path.ends_with(".rs") {
            continue;
        }
        let rel = normalize_relative_path(path);
        if tracked_diff.contains(&format!("diff --git a/{rel} b/{rel}")) {
            continue;
        }
        if let Ok(content) = fs::read_to_string(workspace_root.join(&rel)) {
            append_synthetic_diff(&mut out, &rel, &content);
        }
    }
    out
}

fn append_synthetic_diff(out: &mut String, rel_path: &str, content: &str) {
    out.push_str(&format!(
        "diff --git a/{rel_path} b/{rel_path}\nnew file mode 100644\n"
    ));
    let lines: Vec<&str> = content.lines().collect();
    if lines.is_empty() {
        return;
    }
    out.push_str(&format!(
        "--- /dev/null\n+++ b/{rel_path}\n@@ -0,0 +1,{} @@\n",
        lines.len()
    ));
    for line in lines {
        out.push('+');
        out.push_str(line);
        out.push('\n');
    }
    if !content.ends_with('\n') {
        out.push_str("\\ No newline at end of file\n");
    }
}

fn join_diffs(tracked: &str, untracked: &str) -> String {
    if tracked.is_empty() {
        return untracked.to_owned();
    }
    if untracked.is_empty() {
        return tracked.to_owned();
    }
    let sep = if tracked.ends_with('\n') { "" } else { "\n" };
    format!("{tracked}{sep}{untracked}")
}

fn write_temp_diff(dir: &Path, content: &str) -> Result<TempFileGuard, ToolOutcome> {
    fs::create_dir_all(dir).map_err(|err| {
        env_error(
            TOOL_NAME,
            format!("failed to create {}: {err}", dir.display()),
        )
    })?;
    let seq = DIFF_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!("mutants-{}-{seq}.diff", std::process::id()));
    fs::write(&path, content)
        .map_err(|err| env_error(TOOL_NAME, format!("failed to write temp diff: {err}")))?;
    Ok(TempFileGuard { path })
}

fn clean_stale_mutants_out(check_it_dir: &Path) -> Result<(), ToolOutcome> {
    let mutants_out = check_it_dir.join("mutants.out");
    if mutants_out.is_dir() {
        fs::remove_dir_all(&mutants_out)
            .map_err(|err| env_error(TOOL_NAME, format!("failed to clear mutants.out: {err}")))?;
    } else if mutants_out.is_file() {
        fs::remove_file(&mutants_out)
            .map_err(|err| env_error(TOOL_NAME, format!("failed to remove mutants.out: {err}")))?;
    }
    Ok(())
}

fn run_mutants_command(
    run: &MutantsCtx<'_>,
    diff_path: &Path,
    runner: &dyn CommandRunner,
) -> Result<(), ToolOutcome> {
    let spec = build_mutants_command(run, diff_path);
    let output = run_logged(&spec, run.check_it_dir, runner)?;
    if !matches!(output.exit_code, 0 | 2 | 3) {
        let fallback = format!("cargo mutants exited with status {}", output.exit_code);
        return Err(logged_failure(run.check_it_dir, &output, fallback));
    }
    Ok(())
}

fn build_mutants_command(run: &MutantsCtx<'_>, diff_path: &Path) -> CommandSpec {
    apply_step_env(
        CommandSpec::new("cargo")
            .current_dir(&run.ctx.workspace_root)
            .arg("mutants")
            .arg("--in-diff")
            .arg(diff_path.as_os_str())
            .arg("--output")
            .arg(run.check_it_dir.as_os_str())
            .args(["--colors", "never"]),
        run.step,
    )
}

fn read_missed_findings(
    check_it_dir: &Path,
    workspace_root: &Path,
) -> Result<Vec<Finding>, ToolOutcome> {
    let missed_path = check_it_dir.join("mutants.out").join("missed.txt");
    if !missed_path.is_file() {
        return Ok(Vec::new());
    }
    let content = fs::read_to_string(&missed_path)
        .map_err(|err| env_error(TOOL_NAME, format!("failed to read missed.txt: {err}")))?;
    Ok(content
        .lines()
        .filter_map(|line| parse_missed_line(line, workspace_root))
        .collect())
}

fn parse_missed_line(line: &str, workspace_root: &Path) -> Option<Finding> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (raw_path, line_num, message) = split_missed_entry(trimmed)?;
    let rel_path = relative_to_workspace(workspace_root, raw_path);
    let location = Location::new(rel_path, line_num).ok()?;
    Some(Finding {
        tool: TOOL_NAME.to_owned(),
        rule: TOOL_NAME.to_owned(),
        severity: Severity::Warning,
        kind: FindingKind::Rule,
        location,
        message: message.to_owned(),
        end_line: None,
    })
}

fn split_missed_entry(entry: &str) -> Option<(&str, usize, &str)> {
    for (idx, _) in entry.match_indices(": ") {
        if let Some((path, line_num)) = parse_file_and_line(&entry[..idx]) {
            return Some((path, line_num, entry[idx + 2..].trim()));
        }
    }
    None
}

fn parse_file_and_line(prefix: &str) -> Option<(&str, usize)> {
    let (before_last, last) = prefix.rsplit_once(':')?;
    let last_num = parse_positive_usize(last)?;
    if let Some((path, prev)) = before_last.rsplit_once(':')
        && let Some(line_num) = parse_positive_usize(prev)
    {
        return Some((path, line_num));
    }
    Some((before_last, last_num))
}

fn parse_positive_usize(text: &str) -> Option<usize> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse::<usize>().ok().filter(|value| *value > 0)
}

fn run_logged(
    spec: &CommandSpec,
    log_dir: &Path,
    runner: &dyn CommandRunner,
) -> Result<CommandOutput, ToolOutcome> {
    runner.run(spec).map_err(|err| {
        let msg = err.to_string();
        write_log(log_dir, &msg);
        env_error(TOOL_NAME, msg)
    })
}

fn logged_failure(log_dir: &Path, output: &CommandOutput, fallback: String) -> ToolOutcome {
    write_log(log_dir, &combined_output(output));
    env_error(TOOL_NAME, concise_failure_message(output, fallback))
}

fn combined_output(output: &CommandOutput) -> String {
    match (output.stdout.is_empty(), output.stderr.is_empty()) {
        (true, _) => output.stderr.clone(),
        (_, true) => output.stdout.clone(),
        (false, false) => format!("{}\n{}", output.stdout, output.stderr),
    }
}

fn write_log(log_dir: &Path, content: &str) {
    if fs::create_dir_all(log_dir).is_ok() && fs::write(log_dir.join(LOG_FILE), content).is_err() {
        // Preserve the primary tool error when diagnostic logging fails.
    }
}

struct TempFileGuard {
    path: PathBuf,
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if fs::remove_file(&self.path).is_err() {
            // Best-effort cleanup of temp diff file.
        }
    }
}
