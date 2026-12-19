//! Adapter for Error Prone static analysis via `javac`.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use check_it_core::{Finding, FindingKind, Location, PlanStep, Severity, StepSpec, ToolOutcome};
use check_it_platform::{CommandOutput, CommandRunner, CommandSpec};

use crate::context::{
    AdapterContext, ToolLog, apply_step_env, concise_failure_message, env_error,
    parse_positive_usize, relative_to_workspace, resolve_catalog_jar, resolve_check_it_dir,
};
use crate::maven::{
    CLASSPATH_REL, JAVA_FINAL_LOG, build_mvn_command, group_changed_java_by_module,
    missing_jar_error, module_dir, mvn_classpath_args, require_pom_xml,
};
use crate::tool_catalog::{DATAFLOW_ERRORPRONE_JAR, ERROR_PRONE_CORE_JAR, ManagedJar};

const TOOL_NAME: &str = "error-prone";
const JAVAC_EXPORTS: &[&str] = &[
    "api",
    "file",
    "main",
    "model",
    "parser",
    "processing",
    "tree",
    "util",
];
const JAVAC_OPENS: &[&str] = &["code", "comp"];
static TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

struct ErrorProneJars {
    core: PathBuf,
    dataflow: PathBuf,
}

struct EpRun<'a> {
    step: &'a StepSpec,
    ctx: &'a AdapterContext,
    jars: &'a ErrorProneJars,
}

struct ModuleRun<'a> {
    ep: &'a EpRun<'a>,
    module: &'a str,
    files: &'a [String],
}

struct JavacRequest<'a> {
    req: &'a ModuleRun<'a>,
    classpath: &'a OsString,
    processorpath: &'a OsString,
    out_dir: &'a Path,
}

struct EpFindingInput<'a> {
    workspace_root: &'a Path,
    raw_path: &'a str,
    line_num: usize,
    severity: Severity,
    rule: &'a str,
    message: &'a str,
}

/// Runs Error Prone via `javac` against changed Java source files per Maven module.
pub fn run_error_prone(
    plan_step: &PlanStep,
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> ToolOutcome {
    match execute_error_prone(&plan_step.step, ctx, runner) {
        Ok(findings) => ToolOutcome::ScopedFindings(findings),
        Err(outcome) => outcome,
    }
}

fn execute_error_prone(
    step: &StepSpec,
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> Result<Vec<Finding>, ToolOutcome> {
    let grouped = group_changed_java_by_module(ctx.diff_scope.as_ref());
    if grouped.is_empty() {
        return Ok(Vec::new());
    }
    require_pom_xml(&ctx.workspace_root, TOOL_NAME)?;
    let jars = resolve_required_jars(step, &ctx.data_dir)?;
    let ep = EpRun {
        step,
        ctx,
        jars: &jars,
    };
    ensure_missing_classpaths(&ep, &grouped, runner)?;
    run_all_modules(&ep, &grouped, runner)
}

fn resolve_required_jars(step: &StepSpec, data_dir: &Path) -> Result<ErrorProneJars, ToolOutcome> {
    Ok(ErrorProneJars {
        core: resolve_managed_jar(step, data_dir, ERROR_PRONE_CORE_JAR)?,
        dataflow: resolve_managed_jar(step, data_dir, DATAFLOW_ERRORPRONE_JAR)?,
    })
}

fn resolve_managed_jar(
    step: &StepSpec,
    data_dir: &Path,
    jar: ManagedJar,
) -> Result<PathBuf, ToolOutcome> {
    resolve_catalog_jar(&step.env, data_dir, jar).ok_or_else(|| missing_jar_error(TOOL_NAME, jar))
}

fn ensure_missing_classpaths(
    ep: &EpRun<'_>,
    grouped: &BTreeMap<String, Vec<String>>,
    runner: &dyn CommandRunner,
) -> Result<(), ToolOutcome> {
    let missing = missing_classpath_modules(&ep.ctx.workspace_root, grouped);
    if missing.is_empty() {
        return Ok(());
    }
    let args = mvn_classpath_args(missing);
    let spec = build_mvn_command(ep.step, &ep.ctx.workspace_root, args);
    let log_dir = resolve_check_it_dir(ep.ctx);
    let log = ToolLog {
        tool: TOOL_NAME,
        dir: &log_dir,
        file: JAVA_FINAL_LOG,
    };
    run_mvn_classpath(&log, &spec, runner)
}

fn run_mvn_classpath(
    log: &ToolLog<'_>,
    spec: &CommandSpec,
    runner: &dyn CommandRunner,
) -> Result<(), ToolOutcome> {
    let output = log.run(spec, runner)?;
    if output.exit_code != 0 {
        let fallback = format!(
            "mvn classpath build exited with status {}",
            output.exit_code
        );
        return Err(log.failure(&output, fallback));
    }
    Ok(())
}

fn missing_classpath_modules<'a>(
    root: &Path,
    grouped: &'a BTreeMap<String, Vec<String>>,
) -> Vec<&'a str> {
    grouped
        .keys()
        .map(String::as_str)
        .filter(|module| !module_dir(root, module).join(CLASSPATH_REL).is_file())
        .collect()
}

fn run_all_modules(
    ep: &EpRun<'_>,
    grouped: &BTreeMap<String, Vec<String>>,
    runner: &dyn CommandRunner,
) -> Result<Vec<Finding>, ToolOutcome> {
    let mut findings = Vec::new();
    for (module, files) in grouped {
        let req = ModuleRun { ep, module, files };
        findings.extend(run_single_module(&req, runner)?);
    }
    Ok(findings)
}

fn run_single_module(
    req: &ModuleRun<'_>,
    runner: &dyn CommandRunner,
) -> Result<Vec<Finding>, ToolOutcome> {
    let mod_dir = module_dir(&req.ep.ctx.workspace_root, req.module);
    let cp_entries = read_classpath_entries(&mod_dir.join(CLASSPATH_REL))?;
    let classpath = join_cp(&mod_dir, &cp_entries)?;
    let processor_path = join_processorpath(req.ep.jars, &cp_entries)?;
    let out_dir = create_temp_classes_dir(&resolve_check_it_dir(req.ep.ctx))?;
    let javac_req = JavacRequest {
        req,
        classpath: &classpath,
        processorpath: &processor_path,
        out_dir: &out_dir.path,
    };
    let output = runner
        .run(&build_javac_command(&javac_req))
        .map_err(|err| env_error(TOOL_NAME, err.to_string()))?;
    classify_javac_output(&output, &req.ep.ctx.workspace_root)
}

fn read_classpath_entries(cp_file: &Path) -> Result<Vec<PathBuf>, ToolOutcome> {
    let raw = fs::read_to_string(cp_file).map_err(|err| {
        env_error(
            TOOL_NAME,
            format!("failed to read {}: {err}", cp_file.display()),
        )
    })?;
    Ok(std::env::split_paths(raw.trim())
        .filter(|path| !path.as_os_str().is_empty())
        .map(|path| PathBuf::from(path.to_string_lossy().trim()))
        .filter(|path| !path.as_os_str().is_empty())
        .collect())
}

fn join_cp(mod_dir: &Path, entries: &[PathBuf]) -> Result<OsString, ToolOutcome> {
    let mut paths = vec![
        mod_dir.join("target/classes"),
        mod_dir.join("target/test-classes"),
    ];
    paths.extend(entries.iter().cloned());
    join_paths_checked(&paths)
}

fn join_processorpath(jars: &ErrorProneJars, entries: &[PathBuf]) -> Result<OsString, ToolOutcome> {
    let mut paths = vec![jars.core.clone(), jars.dataflow.clone()];
    paths.extend(entries.iter().cloned());
    join_paths_checked(&paths)
}

fn join_paths_checked(paths: &[PathBuf]) -> Result<OsString, ToolOutcome> {
    std::env::join_paths(paths)
        .map_err(|err| env_error(TOOL_NAME, format!("failed to join classpath: {err}")))
}

fn build_javac_command(javac: &JavacRequest<'_>) -> CommandSpec {
    let mut args = base_javac_args();
    args.push("-processorpath".into());
    args.push(javac.processorpath.clone());
    args.push("-Xplugin:ErrorProne -XepDisableWarningsInGeneratedCode".into());
    args.push("-cp".into());
    args.push(javac.classpath.clone());
    args.push("-d".into());
    args.push(javac.out_dir.as_os_str().to_os_string());
    args.extend(javac.req.files.iter().map(OsString::from));
    apply_step_env(
        CommandSpec::new("javac")
            .current_dir(&javac.req.ep.ctx.workspace_root)
            .args(args),
        javac.req.ep.step,
    )
}

fn base_javac_args() -> Vec<OsString> {
    let mut args = module_access_flags();
    args.extend(
        [
            "-XDcompilePolicy=simple",
            "-XDaddTypeAnnotationsToSymbol=true",
            "--should-stop=ifError=FLOW",
            "-Xmaxerrs",
            "10000",
            "-Xmaxwarns",
            "10000",
        ]
        .into_iter()
        .map(OsString::from),
    );
    args
}

fn module_access_flags() -> Vec<OsString> {
    let exports = JAVAC_EXPORTS
        .iter()
        .map(|pkg| format!("-J--add-exports=jdk.compiler/com.sun.tools.javac.{pkg}=ALL-UNNAMED"));
    let opens = JAVAC_OPENS
        .iter()
        .map(|pkg| format!("-J--add-opens=jdk.compiler/com.sun.tools.javac.{pkg}=ALL-UNNAMED"));
    exports.chain(opens).map(OsString::from).collect()
}

fn classify_javac_output(
    output: &CommandOutput,
    workspace_root: &Path,
) -> Result<Vec<Finding>, ToolOutcome> {
    let mut findings = Vec::new();
    let mut plain_error: Option<String> = None;
    for line in output.stderr.lines().chain(output.stdout.lines()) {
        match parse_diagnostic_line(line, workspace_root) {
            DiagnosticLine::Finding(finding) => findings.push(finding),
            DiagnosticLine::PlainError(msg) if plain_error.is_none() => plain_error = Some(msg),
            DiagnosticLine::PlainError(_) | DiagnosticLine::Ignored => {}
        }
    }
    if let Some(msg) = plain_error {
        return Err(env_error(TOOL_NAME, msg));
    }
    check_javac_exit(output, &findings)?;
    Ok(findings)
}

fn check_javac_exit(output: &CommandOutput, findings: &[Finding]) -> Result<(), ToolOutcome> {
    let has_ep_errors = findings.iter().any(|item| item.severity == Severity::Error);
    let fatal_exit = !(0..=1).contains(&output.exit_code);
    if fatal_exit || (output.exit_code != 0 && !has_ep_errors) {
        let fallback = format!("javac exited with status {}", output.exit_code);
        return Err(env_error(
            TOOL_NAME,
            concise_failure_message(output, fallback),
        ));
    }
    Ok(())
}

enum DiagnosticLine {
    Finding(Finding),
    PlainError(String),
    Ignored,
}

fn parse_diagnostic_line(line: &str, workspace_root: &Path) -> DiagnosticLine {
    let trimmed = line.trim();
    let Some((raw_path, line_num, severity, body)) = split_javac_diagnostic(trimmed) else {
        return DiagnosticLine::Ignored;
    };
    if let Some((rule, message)) = split_error_prone_rule(body) {
        return build_ep_finding(&EpFindingInput {
            workspace_root,
            raw_path,
            line_num,
            severity,
            rule,
            message,
        });
    }
    if severity == Severity::Error {
        return DiagnosticLine::PlainError(trimmed.to_owned());
    }
    DiagnosticLine::Ignored
}

fn build_ep_finding(input: &EpFindingInput<'_>) -> DiagnosticLine {
    let rel_path = relative_to_workspace(input.workspace_root, input.raw_path);
    let Ok(location) = Location::new(rel_path, input.line_num) else {
        return DiagnosticLine::Ignored;
    };
    DiagnosticLine::Finding(Finding {
        tool: TOOL_NAME.to_owned(),
        rule: input.rule.to_owned(),
        severity: input.severity,
        kind: FindingKind::Rule,
        location,
        message: input.message.to_owned(),
        end_line: None,
    })
}

fn split_javac_diagnostic(line: &str) -> Option<(&str, usize, Severity, &str)> {
    for (marker, severity) in [
        (": error: ", Severity::Error),
        (": warning: ", Severity::Warning),
    ] {
        if let Some((loc, body)) = line.split_once(marker)
            && let Some((path, line_num)) = parse_java_location(loc)
        {
            return Some((path, line_num, severity, body.trim()));
        }
    }
    None
}

fn parse_java_location(loc: &str) -> Option<(&str, usize)> {
    let (before_last, last) = loc.rsplit_once(':')?;
    let last_num = parse_positive_usize(last)?;
    if let Some((path, prev)) = before_last.rsplit_once(':')
        && path.ends_with(".java")
        && let Some(line_num) = parse_positive_usize(prev)
    {
        return Some((path, line_num));
    }
    before_last
        .ends_with(".java")
        .then_some((before_last, last_num))
}

fn split_error_prone_rule(body: &str) -> Option<(&str, &str)> {
    let rest = body.strip_prefix('[')?;
    let (rule, msg) = rest.split_once(']')?;
    if !is_ep_rule_name(rule) {
        return None;
    }
    Some((rule, msg.trim()))
}

fn is_ep_rule_name(rule: &str) -> bool {
    !rule.is_empty()
        && rule
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
}

fn create_temp_classes_dir(check_it_dir: &Path) -> Result<TempDirGuard, ToolOutcome> {
    let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = check_it_dir.join(format!("ep-classes-{}-{seq}", std::process::id()));
    fs::create_dir_all(&path).map_err(|err| {
        env_error(
            TOOL_NAME,
            format!("failed to create temp classes dir: {err}"),
        )
    })?;
    Ok(TempDirGuard { path })
}

struct TempDirGuard {
    path: PathBuf,
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        if fs::remove_dir_all(&self.path).is_err() {
            // Best-effort cleanup of temp classes directory.
        }
    }
}
