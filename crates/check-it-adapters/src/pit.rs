//! Adapter for PITest mutation coverage via Maven.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use check_it_core::{
    DiffScope, Finding, FindingKind, Location, PlanStep, Severity, StepSpec, ToolOutcome,
};
use check_it_platform::{CommandOutput, CommandRunner, CommandSpec, normalize_relative_path};

use crate::context::{
    AdapterContext, JarLookup, apply_step_env, concise_failure_message, env_error,
    legacy_java_check_dir, resolve_check_it_dir, resolve_tool_jar,
};
use crate::java_ast::{class_name_from_path, is_java_source, is_java_test_source};
use crate::tool_catalog::PITEST_JUNIT5_JAR;

const TOOL_NAME: &str = "pit";
const LOG_FILE: &str = "java-final.log";
const PIT_GOAL: &str = "org.pitest:pitest-maven:1.30.2:mutationCoverage";
const REPORT_REL: &str = "target/pit-reports/mutations.xml";

#[derive(Default)]
struct PitTargets {
    classes: BTreeSet<String>,
    test_patterns: BTreeSet<String>,
}

struct PitRun<'a> {
    step: &'a StepSpec,
    ctx: &'a AdapterContext,
    grouped: &'a BTreeMap<String, Vec<String>>,
    combined: &'a PitTargets,
    pit_jar: &'a Path,
}

/// Runs PITest mutation coverage via Maven against changed Java classes and tests.
pub fn run_pit(
    plan_step: &PlanStep,
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> ToolOutcome {
    match execute_pit(&plan_step.step, ctx, runner) {
        Ok(findings) => ToolOutcome::ScopedFindings(findings),
        Err(outcome) => outcome,
    }
}

fn execute_pit(
    step: &StepSpec,
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> Result<Vec<Finding>, ToolOutcome> {
    let grouped = group_changed_java_by_module(ctx.diff_scope.as_ref());
    if grouped.is_empty() {
        return Ok(Vec::new());
    }
    require_pom_xml(&ctx.workspace_root)?;
    let pit_jar = resolve_pit_jar(step, &ctx.data_dir)?;
    let module_targets = collect_module_targets(&ctx.workspace_root, &grouped);
    let combined = merge_targets(&module_targets);
    remove_stale_reports(&ctx.workspace_root, grouped.keys());
    let run = PitRun {
        step,
        ctx,
        grouped: &grouped,
        combined: &combined,
        pit_jar: &pit_jar,
    };
    run_maven_pit(&run, runner)?;
    collect_all_findings(&ctx.workspace_root, &module_targets)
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

fn resolve_pit_jar(step: &StepSpec, data_dir: &Path) -> Result<PathBuf, ToolOutcome> {
    let legacy_dir = legacy_java_check_dir();
    let lookup = JarLookup {
        step_env: &step.env,
        env_key: PITEST_JUNIT5_JAR.env_key,
        jar_name: PITEST_JUNIT5_JAR.file_name,
        data_dir,
        legacy_dir: legacy_dir.as_deref(),
    };
    resolve_tool_jar(&lookup).ok_or_else(|| {
        env_error(
            TOOL_NAME,
            format!(
                "missing {}; set {}",
                PITEST_JUNIT5_JAR.file_name, PITEST_JUNIT5_JAR.env_key
            ),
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

fn collect_module_targets(
    workspace_root: &Path,
    grouped: &BTreeMap<String, Vec<String>>,
) -> BTreeMap<String, PitTargets> {
    let mut per_module = BTreeMap::new();
    for (module, files) in grouped {
        let targets = targets_for_module(workspace_root, module, files);
        if !targets.classes.is_empty() {
            per_module.insert(module.clone(), targets);
        }
    }
    per_module
}

fn targets_for_module(workspace_root: &Path, module: &str, files: &[String]) -> PitTargets {
    let mut targets = PitTargets::default();
    let mod_dir = module_dir(workspace_root, module);
    for file in files {
        if let Some(class_name) = resolve_target_class(&mod_dir, file) {
            add_test_patterns(&mut targets.test_patterns, &class_name);
            targets.classes.insert(class_name);
        }
    }
    targets
}

fn resolve_target_class(mod_dir: &Path, rel_path: &str) -> Option<String> {
    if !is_java_test_source(rel_path) {
        return Some(class_name_from_path(rel_path));
    }
    let main_rel = matching_main_relative(rel_path)?;
    mod_dir
        .join(&main_rel)
        .is_file()
        .then(|| class_name_from_path(&main_rel))
}

fn matching_main_relative(test_path: &str) -> Option<String> {
    let after_test = test_path.strip_prefix("src/test/java/").or_else(|| {
        test_path
            .split_once("/src/test/java/")
            .map(|(_, rest)| rest)
    })?;
    let stem = after_test.strip_suffix(".java")?;
    let base = ["Tests", "Test", "IT"]
        .into_iter()
        .find_map(|suffix| stem.strip_suffix(suffix))?;
    Some(format!("src/main/java/{base}.java"))
}

fn add_test_patterns(patterns: &mut BTreeSet<String>, class_name: &str) {
    let prefix = match class_name.rsplit_once('.') {
        Some((pkg, _)) => format!("{pkg}.*"),
        None => "*".to_owned(),
    };
    patterns.insert(format!("{prefix}Test"));
    patterns.insert(format!("{prefix}Tests"));
}

fn merge_targets(per_module: &BTreeMap<String, PitTargets>) -> PitTargets {
    let mut combined = PitTargets::default();
    for targets in per_module.values() {
        combined.classes.extend(targets.classes.iter().cloned());
        combined
            .test_patterns
            .extend(targets.test_patterns.iter().cloned());
    }
    combined
}

fn remove_stale_reports<'a>(workspace_root: &Path, modules: impl Iterator<Item = &'a String>) {
    for module in modules {
        let report = module_dir(workspace_root, module).join(REPORT_REL);
        if report.is_file() && fs::remove_file(report).is_err() {
            // Best-effort cleanup of stale PIT report before invoking Maven.
        }
    }
}

fn run_maven_pit(run: &PitRun<'_>, runner: &dyn CommandRunner) -> Result<(), ToolOutcome> {
    let spec = build_mvn_pit_command(run);
    let log_dir = resolve_check_it_dir(run.ctx);
    let output = run_logged(&spec, &log_dir, runner)?;
    if output.exit_code != 0 {
        let fallback = format!("mvn pit exited with status {}", output.exit_code);
        return Err(logged_failure(&log_dir, &output, fallback));
    }
    Ok(())
}

fn build_mvn_pit_command(run: &PitRun<'_>) -> CommandSpec {
    let mut args = mvn_base_args(run.grouped);
    if !run.combined.classes.is_empty() {
        append_pit_args(&mut args, run.combined, run.pit_jar);
    }
    apply_step_env(
        CommandSpec::new("mvn")
            .current_dir(&run.ctx.workspace_root)
            .args(args),
        run.step,
    )
}

fn mvn_base_args(grouped: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    let mut args = vec!["-q".to_owned()];
    append_project_list(&mut args, grouped);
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
    args
}

fn append_project_list(args: &mut Vec<String>, grouped: &BTreeMap<String, Vec<String>>) {
    if grouped.keys().any(String::is_empty) {
        return;
    }
    let list: Vec<&str> = grouped.keys().map(String::as_str).collect();
    args.push("-pl".to_owned());
    args.push(list.join(","));
}

fn append_pit_args(args: &mut Vec<String>, targets: &PitTargets, pit_jar: &Path) {
    let classes: Vec<String> = targets
        .classes
        .iter()
        .flat_map(|cls| [cls.clone(), format!("{cls}$*")])
        .collect();
    let patterns: Vec<&str> = targets.test_patterns.iter().map(String::as_str).collect();
    args.push(PIT_GOAL.to_owned());
    args.push(format!("-DtargetClasses={}", classes.join(",")));
    args.push(format!("-DtargetTests={}", patterns.join(",")));
    args.push("-DexcludedTestClasses=*IT".to_owned());
    args.push("-DfailWhenNoMutations=false".to_owned());
    args.push(format!(
        "-DadditionalClasspathElements={}",
        pit_jar.display()
    ));
    args.push("-DoutputFormats=XML,HTML".to_owned());
    args.push("-DtimestampedReports=false".to_owned());
}

fn collect_all_findings(
    workspace_root: &Path,
    module_targets: &BTreeMap<String, PitTargets>,
) -> Result<Vec<Finding>, ToolOutcome> {
    let mut findings = Vec::new();
    for module in module_targets.keys() {
        findings.extend(collect_module_findings(workspace_root, module)?);
    }
    Ok(findings)
}

fn collect_module_findings(
    workspace_root: &Path,
    module: &str,
) -> Result<Vec<Finding>, ToolOutcome> {
    let mod_dir = module_dir(workspace_root, module);
    let report = mod_dir.join(REPORT_REL);
    if !report.is_file() {
        return handle_missing_report(&mod_dir, module, &report);
    }
    let xml = fs::read_to_string(&report).map_err(|err| {
        env_error(
            TOOL_NAME,
            format!("failed to read {}: {err}", report.display()),
        )
    })?;
    Ok(parse_mutations_xml(&xml, module))
}

fn handle_missing_report(
    mod_dir: &Path,
    module: &str,
    report: &Path,
) -> Result<Vec<Finding>, ToolOutcome> {
    if mod_dir.join("src/test/java").is_dir() {
        return Err(env_error(
            TOOL_NAME,
            format!("missing PIT report at {}", report.display()),
        ));
    }
    let label = if module.is_empty() {
        "pom.xml".to_owned()
    } else {
        format!("{module}/pom.xml")
    };
    let finding = make_finding(
        label,
        1,
        "no tests found; mutation testing skipped".to_owned(),
    );
    Ok(finding.into_iter().collect())
}

fn parse_mutations_xml(xml: &str, module: &str) -> Vec<Finding> {
    let mut findings = Vec::new();
    let mut seen_no_cov = BTreeSet::new();
    for block in mutation_blocks(xml) {
        if let Some(finding) = parse_mutation_block(block, module, &mut seen_no_cov) {
            findings.push(finding);
        }
    }
    findings
}

fn mutation_blocks(xml: &str) -> Vec<&str> {
    let mut blocks = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<mutation ") {
        let from_start = &rest[start..];
        let Some(end) = from_start.find("</mutation>") else {
            break;
        };
        let block_end = end + "</mutation>".len();
        blocks.push(&from_start[..block_end]);
        rest = &from_start[block_end..];
    }
    blocks
}

fn parse_mutation_block(
    block: &str,
    module: &str,
    seen_no_cov: &mut BTreeSet<(String, usize)>,
) -> Option<Finding> {
    let status = extract_attr(block, "status")?;
    let line = extract_tag(block, "lineNumber")?
        .trim()
        .parse::<usize>()
        .ok()?;
    let rel_path = mutation_source_path(block, module)?;
    match status {
        "SURVIVED" => {
            let desc = decode_xml_entities(extract_tag(block, "description").unwrap_or(""));
            make_finding(rel_path, line, format!("Mutant survived: {desc}"))
        }
        "NO_COVERAGE" => {
            if seen_no_cov.insert((rel_path.clone(), line)) {
                make_finding(rel_path, line, "No test runs this line".to_owned())
            } else {
                None
            }
        }
        _ => None,
    }
}

fn mutation_source_path(block: &str, module: &str) -> Option<String> {
    let source_file = decode_xml_entities(extract_tag(block, "sourceFile")?.trim());
    let mutated_class = decode_xml_entities(extract_tag(block, "mutatedClass")?.trim());
    let outer_class = mutated_class.split('$').next().unwrap_or(&mutated_class);
    let prefix = if module.is_empty() {
        String::new()
    } else {
        format!("{module}/")
    };
    let rel_file = match outer_class.rsplit_once('.') {
        Some((pkg, _)) => format!("{}/{source_file}", pkg.replace('.', "/")),
        None => source_file,
    };
    Some(format!("{prefix}src/main/java/{rel_file}"))
}

fn extract_attr<'a>(block: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("{name}=\"");
    let start = block.find(&needle)? + needle.len();
    let len = block[start..].find('"')?;
    Some(&block[start..start + len])
}

fn extract_tag<'a>(block: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = block.find(&open)? + open.len();
    let len = block[start..].find(&close)?;
    Some(&block[start..start + len])
}

fn decode_xml_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after_amp = &rest[amp + 1..];
        let (decoded, consumed) = decode_one_entity(after_amp);
        out.push_str(decoded);
        rest = &after_amp[consumed..];
    }
    out.push_str(rest);
    out
}

fn decode_one_entity(after_amp: &str) -> (&str, usize) {
    for (entity, ch) in [
        ("lt;", "<"),
        ("gt;", ">"),
        ("amp;", "&"),
        ("quot;", "\""),
        ("apos;", "'"),
    ] {
        if after_amp.starts_with(entity) {
            return (ch, entity.len());
        }
    }
    ("&", 0)
}

fn make_finding(rel_path: String, line: usize, message: String) -> Option<Finding> {
    let location = Location::new(rel_path, line).ok()?;
    Some(Finding {
        tool: TOOL_NAME.to_owned(),
        rule: TOOL_NAME.to_owned(),
        severity: Severity::Warning,
        kind: FindingKind::Rule,
        location,
        message,
        end_line: None,
    })
}

fn module_dir(root: &Path, module: &str) -> PathBuf {
    if module.is_empty() {
        root.to_path_buf()
    } else {
        root.join(module)
    }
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
