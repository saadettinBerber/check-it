//! Adapter for Checkstyle main/test analysis, embedded rules, and diff scoping.

use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use check_it_core::{
    DiffScope, Finding, FindingKind, Location, PlanStep, ScopeMode, Severity, StepSpec, ToolOutcome,
};
use check_it_platform::{CommandOutput, CommandRunner, CommandSpec};

use crate::context::{
    AdapterContext, JarLookup, apply_step_env, concise_failure_message, env_error,
    relative_to_workspace, resolve_tool_jar, write_file_idempotent_atomic,
};
use crate::java_ast::{
    AstRequest, MethodRange, changed_method_ranges, is_java_source, is_java_test_source,
    run_checkstyle_ast_in,
};

const TOOL_NAME: &str = "checkstyle";
const CHECKSTYLE_ENV_KEY: &str = "CHECKSTYLE_JAR";
const CHECKSTYLE_JAR_NAME: &str = "checkstyle-14.4.0-all.jar";
const LEGACY_JAVA_CHECK_DIR: &str = ".local/share/java-check";
const DEFAULT_RULE: &str = "checkstyle";
const STATEMENT_COUNT_ID: &str = r#"value="statementCountError"/>"#;
const MAX_PROPERTY_PREFIX: &str = r#"<property name="max" value=""#;
const DEFAULT_MAX_MESSAGE: &str = "more than 20 statements";
const CLASS_LINE_RULES: &[&str] = &[
    "classSize",
    "lombokConstructor",
    "sharedTestState",
    "fixedTestOrder",
];

const EMBEDDED_MAIN_XML: &str = include_str!("../assets/checkstyle.xml");
const EMBEDDED_TEST_XML: &str = include_str!("../assets/checkstyle-test.xml");

/// Runs Checkstyle separately for changed main and test Java sources.
pub fn run_checkstyle(
    plan_step: &PlanStep,
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> ToolOutcome {
    match execute_checkstyle(plan_step, ctx, runner) {
        Ok(findings) => ToolOutcome::ScopedFindings(findings),
        Err(outcome) => outcome,
    }
}

fn execute_checkstyle(
    plan_step: &PlanStep,
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> Result<Vec<Finding>, ToolOutcome> {
    let split = split_java_sources(ctx.diff_scope.as_ref());
    if split.is_empty() {
        return Ok(Vec::new());
    }
    let jar = resolve_checkstyle_jar(ctx, &plan_step.step.env)?;
    let configs = write_configs(ctx).map_err(|err| env_error(TOOL_NAME, err))?;
    let scope_inputs = ScopeInputs {
        jar: &jar,
        plan_step,
        ctx,
        split: &split,
    };
    let scope_data = resolve_scope_data(&scope_inputs, runner)?;
    let req = RunConfigs {
        jar: &jar,
        step: &plan_step.step,
        ctx,
        configs: &configs,
    };
    run_groups(&req, &scope_data, runner)
}

pub(crate) fn resolve_checkstyle_jar(
    ctx: &AdapterContext,
    step_env: &BTreeMap<String, String>,
) -> Result<PathBuf, ToolOutcome> {
    let legacy_dir = legacy_java_check_dir();
    let lookup = JarLookup {
        step_env,
        env_key: CHECKSTYLE_ENV_KEY,
        jar_name: CHECKSTYLE_JAR_NAME,
        data_dir: &ctx.data_dir,
        legacy_dir: legacy_dir.as_deref(),
    };
    resolve_tool_jar(&lookup).ok_or_else(|| {
        env_error(
            TOOL_NAME,
            format!("missing Checkstyle JAR ({CHECKSTYLE_JAR_NAME}); set {CHECKSTYLE_ENV_KEY}"),
        )
    })
}

fn legacy_java_check_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|home| PathBuf::from(home).join(LEGACY_JAVA_CHECK_DIR))
}

struct JavaSourceSplit {
    main_files: Vec<String>,
    test_files: Vec<String>,
}

impl JavaSourceSplit {
    fn is_empty(&self) -> bool {
        self.main_files.is_empty() && self.test_files.is_empty()
    }

    fn all_files(&self) -> Vec<String> {
        let mut all = self.main_files.clone();
        all.extend(self.test_files.iter().cloned());
        all
    }
}

struct ScopeInputs<'a> {
    jar: &'a Path,
    plan_step: &'a PlanStep,
    ctx: &'a AdapterContext,
    split: &'a JavaSourceSplit,
}

struct ScopeData {
    main_files: Vec<String>,
    test_files: Vec<String>,
    changed_methods: Option<BTreeMap<String, Vec<MethodRange>>>,
}

struct ConfigPaths {
    main_xml: PathBuf,
    test_xml: PathBuf,
    properties: PathBuf,
}

struct RunConfigs<'a> {
    jar: &'a Path,
    step: &'a StepSpec,
    ctx: &'a AdapterContext,
    configs: &'a ConfigPaths,
}

struct GroupInvocation<'a> {
    req: &'a RunConfigs<'a>,
    config_xml: &'a Path,
    files: &'a [String],
}

fn split_java_sources(scope: Option<&DiffScope>) -> JavaSourceSplit {
    let (mut main_files, mut test_files) = (Vec::new(), Vec::new());
    let iter = scope.into_iter().flat_map(DiffScope::iter);
    for (path, _diff) in iter.filter(|(path, _)| is_java_source(path)) {
        if is_java_test_source(path) {
            test_files.push(path.to_owned());
        } else {
            main_files.push(path.to_owned());
        }
    }
    JavaSourceSplit {
        main_files,
        test_files,
    }
}

fn write_configs(ctx: &AdapterContext) -> Result<ConfigPaths, String> {
    let dir = config_output_dir(ctx);
    let main_content = apply_max_body(EMBEDDED_MAIN_XML, ctx.max_body)?;
    let props_content = format_properties(&ctx.workspace_root);
    Ok(ConfigPaths {
        main_xml: write_config_file(&dir, "checkstyle.xml", &main_content)?,
        test_xml: write_config_file(&dir, "checkstyle-test.xml", EMBEDDED_TEST_XML)?,
        properties: write_config_file(&dir, "checkstyle.properties", &props_content)?,
    })
}

fn write_config_file(dir: &Path, name: &str, content: &str) -> Result<PathBuf, String> {
    write_file_idempotent_atomic(dir, name, content.as_bytes()).map_err(|err| err.to_string())
}

fn config_output_dir(ctx: &AdapterContext) -> PathBuf {
    ctx.target_dir
        .as_deref()
        .or(ctx.git_dir.as_deref())
        .unwrap_or(&ctx.temp_dir)
        .join("check-it")
}

fn apply_max_body(xml: &str, max_body: Option<NonZeroUsize>) -> Result<String, String> {
    let Some(limit) = max_body else {
        return Ok(xml.to_owned());
    };
    let limit_str = limit.get().to_string();
    let updated = replace_statement_count_max(xml, &limit_str)?;
    Ok(updated.replace(
        DEFAULT_MAX_MESSAGE,
        &format!("more than {limit_str} statements"),
    ))
}

fn replace_statement_count_max(xml: &str, limit_str: &str) -> Result<String, String> {
    let id_pos = xml
        .find(STATEMENT_COUNT_ID)
        .ok_or_else(|| "missing statementCountError in embedded checkstyle.xml".to_owned())?;
    let after_id = &xml[id_pos..];
    let max_offset = after_id
        .find(MAX_PROPERTY_PREFIX)
        .ok_or_else(|| "missing max property for statementCountError".to_owned())?;
    let value_start = id_pos + max_offset + MAX_PROPERTY_PREFIX.len();
    let value_len = xml[value_start..]
        .find('"')
        .ok_or_else(|| "unterminated max property value".to_owned())?;
    let mut out = String::with_capacity(xml.len());
    out.push_str(&xml[..value_start]);
    out.push_str(limit_str);
    out.push_str(&xml[value_start + value_len..]);
    Ok(out)
}

fn format_properties(workspace_root: &Path) -> String {
    let suppressions = workspace_root
        .join("java-check-suppressions.xml")
        .to_string_lossy()
        .replace('\\', "/");
    format!("java-check.suppressions={suppressions}\n")
}

fn resolve_scope_data(
    inputs: &ScopeInputs<'_>,
    runner: &dyn CommandRunner,
) -> Result<ScopeData, ToolOutcome> {
    if inputs.plan_step.scope_mode == ScopeMode::WholeFile {
        return Ok(ScopeData {
            main_files: inputs.split.main_files.clone(),
            test_files: inputs.split.test_files.clone(),
            changed_methods: None,
        });
    }
    let changed = collect_changed_methods(inputs, runner)?;
    Ok(ScopeData {
        main_files: filter_non_empty(&inputs.split.main_files, &changed),
        test_files: filter_non_empty(&inputs.split.test_files, &changed),
        changed_methods: Some(changed),
    })
}

fn collect_changed_methods(
    inputs: &ScopeInputs<'_>,
    runner: &dyn CommandRunner,
) -> Result<BTreeMap<String, Vec<MethodRange>>, ToolOutcome> {
    let request = AstRequest {
        jar_path: inputs.jar,
        cwd: Some(&inputs.ctx.workspace_root),
        step_env: Some(&inputs.plan_step.step.env),
    };
    let all_files = inputs.split.all_files();
    let ranges_by_file = run_checkstyle_ast_in(&request, &all_files, runner)
        .map_err(|msg| env_error(TOOL_NAME, msg))?;
    Ok(filter_changed_methods(
        inputs.ctx.diff_scope.as_ref(),
        ranges_by_file,
    ))
}

fn filter_changed_methods(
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

fn filter_non_empty(
    files: &[String],
    changed_methods: &BTreeMap<String, Vec<MethodRange>>,
) -> Vec<String> {
    files
        .iter()
        .filter(|file| changed_methods.contains_key(*file))
        .cloned()
        .collect()
}

fn run_groups(
    req: &RunConfigs<'_>,
    scope_data: &ScopeData,
    runner: &dyn CommandRunner,
) -> Result<Vec<Finding>, ToolOutcome> {
    let main_call = group_call(req, &req.configs.main_xml, &scope_data.main_files);
    let test_call = group_call(req, &req.configs.test_xml, &scope_data.test_files);
    let mut findings = run_single_group(&main_call, runner)?;
    findings.extend(run_single_group(&test_call, runner)?);
    Ok(apply_method_scope(
        findings,
        scope_data.changed_methods.as_ref(),
    ))
}

fn group_call<'a>(
    req: &'a RunConfigs<'a>,
    config_xml: &'a Path,
    files: &'a [String],
) -> GroupInvocation<'a> {
    GroupInvocation {
        req,
        config_xml,
        files,
    }
}

fn run_single_group(
    call: &GroupInvocation<'_>,
    runner: &dyn CommandRunner,
) -> Result<Vec<Finding>, ToolOutcome> {
    if call.files.is_empty() {
        return Ok(Vec::new());
    }
    let spec = build_checkstyle_command(call);
    let output = runner
        .run(&spec)
        .map_err(|err| env_error(TOOL_NAME, err.to_string()))?;
    classify_group_output(&output, &call.req.ctx.workspace_root)
}

fn build_checkstyle_command(call: &GroupInvocation<'_>) -> CommandSpec {
    let spec = CommandSpec::new("java")
        .current_dir(&call.req.ctx.workspace_root)
        .arg("-jar")
        .arg(call.req.jar.as_os_str())
        .arg("-c")
        .arg(call.config_xml.as_os_str())
        .arg("-p")
        .arg(call.req.configs.properties.as_os_str())
        .args(call.files);
    apply_step_env(spec, call.req.step)
}

fn classify_group_output(
    output: &CommandOutput,
    workspace_root: &Path,
) -> Result<Vec<Finding>, ToolOutcome> {
    let findings: Vec<Finding> = output
        .stdout
        .lines()
        .filter_map(|line| parse_checkstyle_line(line, workspace_root))
        .collect();
    let has_errors = findings.iter().any(|item| item.severity == Severity::Error);
    if output.exit_code != 0 && !has_errors {
        let fallback = format!("checkstyle exited with status {}", output.exit_code);
        return Err(env_error(
            TOOL_NAME,
            concise_failure_message(output, fallback),
        ));
    }
    Ok(findings)
}

fn parse_checkstyle_line(line: &str, workspace_root: &Path) -> Option<Finding> {
    let (severity, rest) = parse_severity_prefix(line.trim())?;
    let (raw_path, line_num, raw_msg) = split_location_message(rest)?;
    let (message, rule) = split_trailing_rule(raw_msg);
    let rel_path = relative_to_workspace(workspace_root, raw_path);
    let location = Location::new(rel_path, line_num).ok()?;
    Some(Finding {
        tool: TOOL_NAME.to_owned(),
        rule: rule.to_owned(),
        severity,
        kind: FindingKind::Rule,
        location,
        message: message.to_owned(),
        end_line: None,
    })
}

fn parse_severity_prefix(line: &str) -> Option<(Severity, &str)> {
    if let Some(rest) = line.strip_prefix("[ERROR] ") {
        return Some((Severity::Error, rest));
    }
    line.strip_prefix("[WARN] ")
        .map(|rest| (Severity::Warning, rest))
}

fn split_location_message(rest: &str) -> Option<(&str, usize, &str)> {
    for (idx, _) in rest.match_indices(": ") {
        let prefix = &rest[..idx];
        if let Some((path, line_num)) = parse_file_and_line(prefix) {
            return Some((path, line_num, rest[idx + 2..].trim()));
        }
    }
    None
}

fn parse_file_and_line(prefix: &str) -> Option<(&str, usize)> {
    let (before_last, last) = prefix.rsplit_once(':')?;
    let last_num = parse_positive_digits(last)?;
    if let Some((path, prev)) = before_last.rsplit_once(':')
        && let Some(line_num) = parse_positive_digits(prev)
    {
        return Some((path, line_num));
    }
    Some((before_last, last_num))
}

fn parse_positive_digits(text: &str) -> Option<usize> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse::<usize>().ok().filter(|value| *value > 0)
}

fn split_trailing_rule(message: &str) -> (&str, &str) {
    let Some(without_bracket) = message.strip_suffix(']') else {
        return (message, DEFAULT_RULE);
    };
    let Some((body, rule)) = without_bracket.rsplit_once(" [") else {
        return (message, DEFAULT_RULE);
    };
    if is_rule_name(rule) {
        (body.trim_end(), rule)
    } else {
        (message, DEFAULT_RULE)
    }
}

fn is_rule_name(rule: &str) -> bool {
    !rule.is_empty()
        && rule
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn apply_method_scope(
    findings: Vec<Finding>,
    changed_methods: Option<&BTreeMap<String, Vec<MethodRange>>>,
) -> Vec<Finding> {
    let Some(changed_methods) = changed_methods else {
        return findings;
    };
    findings
        .into_iter()
        .filter(|finding| is_finding_in_changed_methods(finding, changed_methods))
        .collect()
}

fn is_finding_in_changed_methods(
    finding: &Finding,
    changed_methods: &BTreeMap<String, Vec<MethodRange>>,
) -> bool {
    let Some(line) = finding.location.line() else {
        return false;
    };
    let Some(ranges) = changed_methods.get(finding.location.path()) else {
        return false;
    };
    if CLASS_LINE_RULES.contains(&finding.rule.as_str()) {
        ranges.iter().any(|range| range.type_line == line)
    } else {
        ranges
            .iter()
            .any(|range| range.start <= line && line <= range.end)
    }
}
