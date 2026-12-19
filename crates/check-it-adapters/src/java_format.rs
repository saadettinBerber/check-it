//! Adapter for `google-java-format` check and apply modes with pure-Rust line diffing.

use std::fs;
use std::path::{Path, PathBuf};

use check_it_core::{
    DiffScope, FileDiff, Finding, FindingKind, FormatMode, LineRange, Location, PlanStep,
    ScopeMode, Severity, StepSpec, ToolOutcome,
};
use check_it_platform::{CommandOutput, CommandRunner, CommandSpec, normalize_relative_path};

use crate::context::{
    AdapterContext, JarLookup, apply_step_env, concise_failure_message, env_error, resolve_tool_jar,
};

const TOOL_NAME: &str = "google-java-format";
const JAR_ENV_KEY: &str = "GOOGLE_JAVA_FORMAT_JAR";
const JAR_NAME: &str = "google-java-format-2.0.0-all-deps.jar";
const LEGACY_SUBDIR: &str = ".local/share/java-check";
const JAVAC_EXPORTS: &[&str] = &["api", "code", "file", "parser", "tree", "util"];
const FORMAT_RULE: &str = "format";
const FORMAT_HINT: &str = "check-it --format";
const JAVA_ROOTS: &[&str] = &["src/main/java/", "src/test/java/"];

struct FormatTarget<'a> {
    path: &'a str,
    ranges: Vec<(usize, usize)>,
}

struct FormatRun<'a> {
    step: &'a StepSpec,
    ctx: &'a AdapterContext,
    jar_path: &'a Path,
    runner: &'a dyn CommandRunner,
}

/// Runs `google-java-format` against changed Java source files in `ctx.diff_scope`.
pub fn run_java_format(
    plan_step: &PlanStep,
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> ToolOutcome {
    let targets = collect_targets(ctx.diff_scope.as_ref(), plan_step.scope_mode);
    if targets.is_empty() {
        return ToolOutcome::ScopedFindings(Vec::new());
    }
    let Some(jar_path) = find_formatter_jar(&plan_step.step, &ctx.data_dir) else {
        return env_error(TOOL_NAME, missing_jar_message(&ctx.data_dir));
    };
    let run = FormatRun {
        step: &plan_step.step,
        ctx,
        jar_path: &jar_path,
        runner,
    };
    run_targets(&targets, &run)
}

fn run_targets(targets: &[FormatTarget<'_>], run: &FormatRun<'_>) -> ToolOutcome {
    let mut findings = Vec::new();
    for target in targets {
        match run_single_target(target, run) {
            Ok(Some(finding)) => findings.push(finding),
            Ok(None) => {}
            Err(outcome) => return outcome,
        }
    }
    ToolOutcome::ScopedFindings(findings)
}

fn run_single_target(
    target: &FormatTarget<'_>,
    run: &FormatRun<'_>,
) -> Result<Option<Finding>, ToolOutcome> {
    let spec = build_command_spec(target, run);
    let output = run
        .runner
        .run(&spec)
        .map_err(|err| env_error(TOOL_NAME, err.to_string()))?;
    if output.exit_code != 0 {
        return Err(exit_status_error(&output));
    }
    match run.ctx.format_mode {
        FormatMode::CheckOnly => {
            compare_with_disk(target.path, &output.stdout, &run.ctx.workspace_root)
        }
        FormatMode::Apply => Ok(None),
    }
}

fn compare_with_disk(
    rel_path: &str,
    formatted: &str,
    workspace_root: &Path,
) -> Result<Option<Finding>, ToolOutcome> {
    let full_path = workspace_root.join(rel_path);
    let original = fs::read_to_string(&full_path)
        .map_err(|err| env_error(TOOL_NAME, format!("failed to read {rel_path}: {err}")))?;
    let Some(line) = first_changed_line(&original, formatted) else {
        return Ok(None);
    };
    build_format_finding(rel_path, line).map(Some)
}

fn first_changed_line(original: &str, formatted: &str) -> Option<usize> {
    let orig = original.replace("\r\n", "\n");
    let fmt = formatted.replace("\r\n", "\n");
    if orig == fmt {
        return None;
    }
    let orig_lines: Vec<&str> = orig.split('\n').collect();
    let fmt_lines: Vec<&str> = fmt.split('\n').collect();
    let max_len = orig_lines.len().max(fmt_lines.len());
    let first_diff = (0..max_len)
        .find(|&idx| orig_lines.get(idx) != fmt_lines.get(idx))
        .unwrap_or(0);
    Some(first_diff + 1)
}

fn build_format_finding(rel_path: &str, line: usize) -> Result<Finding, ToolOutcome> {
    let location =
        Location::new(rel_path, line).map_err(|err| env_error(TOOL_NAME, err.to_string()))?;
    Ok(Finding {
        tool: TOOL_NAME.to_owned(),
        rule: FORMAT_RULE.to_owned(),
        severity: Severity::Error,
        kind: FindingKind::Format,
        location,
        message: FORMAT_HINT.to_owned(),
        end_line: None,
    })
}

fn build_command_spec(target: &FormatTarget<'_>, run: &FormatRun<'_>) -> CommandSpec {
    let mut args = base_java_args(run.jar_path);
    if run.ctx.format_mode == FormatMode::Apply {
        args.push("--replace".to_owned());
    }
    for (start, end) in &target.ranges {
        args.push("--lines".to_owned());
        args.push(format!("{start}:{end}"));
    }
    args.push(target.path.to_owned());
    let spec = CommandSpec::new("java")
        .current_dir(&run.ctx.workspace_root)
        .args(args);
    apply_step_env(spec, run.step)
}

fn base_java_args(jar_path: &Path) -> Vec<String> {
    let mut args: Vec<String> = JAVAC_EXPORTS
        .iter()
        .map(|pkg| format!("--add-exports=jdk.compiler/com.sun.tools.javac.{pkg}=ALL-UNNAMED"))
        .collect();
    args.push("-jar".to_owned());
    args.push(jar_path.to_string_lossy().into_owned());
    args.push("--aosp".to_owned());
    args.push("--skip-sorting-imports".to_owned());
    args.push("--skip-removing-unused-imports".to_owned());
    args
}

fn exit_status_error(output: &CommandOutput) -> ToolOutcome {
    let fallback = format!("{TOOL_NAME} exited with status {}", output.exit_code);
    env_error(TOOL_NAME, concise_failure_message(output, fallback))
}

fn find_formatter_jar(step: &StepSpec, data_dir: &Path) -> Option<PathBuf> {
    let legacy_dir = legacy_jar_dir();
    let lookup = JarLookup {
        step_env: &step.env,
        env_key: JAR_ENV_KEY,
        jar_name: JAR_NAME,
        data_dir,
        legacy_dir: legacy_dir.as_deref(),
    };
    resolve_tool_jar(&lookup)
}

fn legacy_jar_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|home| PathBuf::from(home).join(LEGACY_SUBDIR))
}

fn missing_jar_message(data_dir: &Path) -> String {
    format!(
        "missing {JAR_NAME}; set {JAR_ENV_KEY} or place it in {}",
        data_dir.display()
    )
}

fn collect_targets(diff_scope: Option<&DiffScope>, scope_mode: ScopeMode) -> Vec<FormatTarget<'_>> {
    let Some(scope) = diff_scope else {
        return Vec::new();
    };
    scope
        .iter()
        .filter_map(|(path, diff)| target_from_diff(path, diff, scope_mode))
        .collect()
}

fn target_from_diff<'a>(
    path: &'a str,
    diff: &FileDiff,
    scope_mode: ScopeMode,
) -> Option<FormatTarget<'a>> {
    if !is_java_source_path(path) {
        return None;
    }
    match (diff, scope_mode) {
        (FileDiff::WholeFile, _) | (FileDiff::Tracked(_), ScopeMode::WholeFile) => {
            Some(FormatTarget {
                path,
                ranges: Vec::new(),
            })
        }
        (FileDiff::Tracked(raw_ranges), ScopeMode::ChangedLines) => {
            let ranges = merge_ranges(raw_ranges);
            (!ranges.is_empty()).then_some(FormatTarget { path, ranges })
        }
    }
}

fn is_java_source_path(raw: &str) -> bool {
    let path = normalize_relative_path(raw);
    if !path.ends_with(".java") {
        return false;
    }
    let file_name = path.rsplit('/').next().unwrap_or(&path);
    if matches!(file_name, "package-info.java" | "module-info.java") {
        return false;
    }
    matches_java_source_root(&path)
}

fn matches_java_source_root(path: &str) -> bool {
    for root in JAVA_ROOTS {
        if let Some(rest) = path.strip_prefix(root) {
            return rest.len() > ".java".len();
        }
        let nested = format!("/{root}");
        if let Some((_, rest)) = path.split_once(&nested) {
            return rest.len() > ".java".len();
        }
    }
    false
}

fn merge_ranges(ranges: &[LineRange]) -> Vec<(usize, usize)> {
    let mut sorted: Vec<(usize, usize)> = ranges.iter().map(|r| (r.start(), r.end())).collect();
    sorted.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (start, end) in sorted {
        match merged.last_mut() {
            Some((_, prev_end)) if start <= prev_end.saturating_add(1) => {
                *prev_end = (*prev_end).max(end);
            }
            _ => merged.push((start, end)),
        }
    }
    merged
}
