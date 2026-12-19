//! Adapter for Error Prone static analysis via `javac`.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use check_it_core::{
    DiffScope, Finding, FindingKind, Location, PlanStep, Severity, StepSpec, ToolOutcome,
};
use check_it_platform::{CommandOutput, CommandRunner, CommandSpec, normalize_relative_path};

use crate::context::{
    AdapterContext, JarLookup, apply_step_env, concise_failure_message, env_error,
    legacy_java_check_dir, relative_to_workspace, resolve_check_it_dir, resolve_tool_jar,
};
use crate::java_ast::is_java_source;
use crate::tool_catalog::{DATAFLOW_ERRORPRONE_JAR, ERROR_PRONE_CORE_JAR, ManagedJar};

const TOOL_NAME: &str = "error-prone";
const LOG_FILE: &str = "java-final.log";
const CLASSPATH_REL: &str = "target/classpath.txt";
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
    require_pom_xml(&ctx.workspace_root)?;
    let jars = resolve_required_jars(step, &ctx.data_dir)?;
    let ep = EpRun {
        step,
        ctx,
        jars: &jars,
    };
    ensure_missing_classpaths(&ep, &grouped, runner)?;
    run_all_modules(&ep, &grouped, runner)
}

fn require_pom_xml(workspace_root: &Path) -> Result<(), ToolOutcome> {
    if workspace_root.join("pom.xml").is_file() {
        Ok(())
    } else {
        Err(env_error(
            TOOL_NAME,
            "missing pom.xml in workspace root".to_owned(),
        ))
    }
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
    let legacy_dir = legacy_java_check_dir();
    let lookup = JarLookup {
        step_env: &step.env,
        env_key: jar.env_key,
        jar_name: jar.file_name,
        data_dir,
        legacy_dir: legacy_dir.as_deref(),
    };
    resolve_tool_jar(&lookup).ok_or_else(|| {
        env_error(
            TOOL_NAME,
            format!("missing {}; set {}", jar.file_name, jar.env_key),
        )
    })
}

fn group_changed_java_by_module(scope: Option<&DiffScope>) -> BTreeMap<String, Vec<String>> {
    let mut grouped: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (path, _) in scope.into_iter().flat_map(DiffScope::iter) {
        if !is_java_source(path) {
            continue;
        }
        let rel = normalize_relative_path(path);
        grouped
            .entry(module_of_java_path(&rel).to_owned())
            .or_default()
            .push(rel);
    }
    grouped
}

fn module_of_java_path(rel_path: &str) -> &str {
    for segment in ["src/main/java/", "src/test/java/"] {
        if rel_path.starts_with(segment) {
            return "";
        }
        let needle = format!("/{segment}");
        if let Some(pos) = rel_path.find(&needle) {
            return &rel_path[..pos];
        }
    }
    ""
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
    let spec = build_mvn_classpath_command(ep.step, &ep.ctx.workspace_root, &missing);
    let log_dir = resolve_check_it_dir(ep.ctx);
    let output = run_logged(&spec, &log_dir, runner)?;
    if output.exit_code != 0 {
        let fallback = format!(
            "mvn classpath build exited with status {}",
            output.exit_code
        );
        return Err(logged_failure(&log_dir, &output, fallback));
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

fn build_mvn_classpath_command(step: &StepSpec, root: &Path, modules: &[&str]) -> CommandSpec {
    let mut args = vec!["-q".to_owned()];
    append_project_list(&mut args, modules);
    args.extend(
        [
            "-am",
            "process-test-classes",
            "dependency:build-classpath",
            "-Dmdep.outputFile=target/classpath.txt",
        ]
        .into_iter()
        .map(str::to_owned),
    );
    apply_step_env(CommandSpec::new("mvn").current_dir(root).args(args), step)
}

fn append_project_list(args: &mut Vec<String>, modules: &[&str]) {
    if modules.iter().any(|module| module.is_empty()) {
        return;
    }
    args.push("-pl".to_owned());
    args.push(modules.join(","));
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

fn parse_positive_usize(text: &str) -> Option<usize> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse::<usize>().ok().filter(|value| *value > 0)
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

fn module_dir(root: &Path, module: &str) -> PathBuf {
    if module.is_empty() {
        root.to_path_buf()
    } else {
        root.join(module)
    }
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
