mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use check_it_adapters::{AdapterContext, execute_plan, run_custom_step, run_format_pass};
use check_it_core::{
    DiffScope, ExecutionPlan, FileDiff, FindingKind, FormatMode, LayerOrigin, LineRange,
    OutputMode, PlanGroup, PlanStep, ScopeMode, Severity, StepKind, StepSpec, ToolOutcome,
};
use check_it_platform::{CommandSpec, PlatformError};
use tempfile::TempDir;

use common::{RecordingRunner, assert_env_error, builtin_step, command_output, context_at};

#[test]
fn custom_step_maps_exit_zero_to_clean_one_to_finding_and_two_plus_to_env_error() {
    let ctx = context_at(PathBuf::from("/repo"), PathBuf::from("/tmp"));
    let step = custom_argv_step("policy", &["check-policy", "--fast"], "crates/app");
    let clean = RecordingRunner::returning(command_output(0, "", ""));
    let fail_one = RecordingRunner::returning(command_output(1, "", "rule violated"));

    assert_eq!(
        run_custom_step(&step, &ctx, &clean),
        ToolOutcome::Findings(Vec::new())
    );
    assert_single_custom_finding(run_custom_step(&step, &ctx, &fail_one));
    assert_custom_call_env_and_cwd(&fail_one);
    assert_custom_env_errors(&step, &ctx);
}

#[test]
fn parallel_execution_returns_outcomes_in_plan_order_regardless_of_completion() {
    let ctx = context_at(PathBuf::from("/repo"), PathBuf::from("/tmp"));
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let gate_clone = Arc::clone(&gate);
    let runner = RecordingRunner::with_fn(move |spec| run_gated_step(spec, &gate_clone));
    let plan = parallel_plan(&["first", "second"]);

    let outcomes = execute_plan(&plan, &ctx, &runner);

    let messages: Vec<&str> = outcomes.iter().map(extract_finding_message).collect();
    assert_eq!(messages, vec!["first-msg", "second-msg"]);
}

#[test]
fn worker_panic_is_converted_to_environment_error() {
    let ctx = context_at(PathBuf::from("/repo"), PathBuf::from("/tmp"));
    let runner = RecordingRunner::with_fn(|spec| {
        if spec.program == "boom" {
            panic!("simulated worker crash");
        }
        Ok(command_output(1, "still ran", ""))
    });
    let plan = parallel_plan(&["boom", "healthy"]);

    let outcomes = execute_plan(&plan, &ctx, &runner);

    assert_eq!(outcomes.len(), 2);
    assert_env_error(outcomes[0].clone(), "boom", "simulated worker crash");
    assert_eq!(extract_finding_message(&outcomes[1]), "still ran");
}

#[test]
fn executes_java_builtin_steps_through_executor() {
    let tmp = TempDir::new().expect("create tempdir");
    let ctx = setup_java_fixture(&tmp);
    let runner = RecordingRunner::with_fn(java_stub_response);
    let plan = java_plan();

    let outcomes = execute_plan(&plan, &ctx, &runner);

    assert_eq!(outcomes.len(), 3);
    assert!(outcomes.iter().all(|item| matches!(
        item,
        ToolOutcome::ScopedFindings(_) | ToolOutcome::Findings(_)
    )));
    assert_java_programs_invoked(&runner.calls());
}

#[test]
fn run_format_pass_applies_formatters_regardless_of_ctx_mode() {
    let tmp = TempDir::new().expect("create tempdir");
    let mut ctx = setup_java_fixture(&tmp);
    ctx.format_mode = FormatMode::CheckOnly;
    let runner = RecordingRunner::returning(command_output(0, "", ""));
    let plan = mixed_format_and_check_plan();

    let outcomes = run_format_pass(&plan, &ctx, &runner);

    assert_eq!(outcomes.len(), 2);
    assert!(
        outcomes
            .iter()
            .all(|item| !matches!(item, ToolOutcome::EnvironmentError { .. }))
    );
    assert_only_format_apply_calls(&runner.calls());
}

#[test]
fn executes_final_builtin_steps_through_executor() {
    let tmp = TempDir::new().expect("create tempdir");
    let ctx = setup_final_fixture(&tmp);
    let runner = RecordingRunner::with_fn(final_stub_response);
    let plan = final_plan();

    let outcomes = execute_plan(&plan, &ctx, &runner);

    assert_eq!(outcomes.len(), 3);
    assert!(outcomes.iter().all(|item| matches!(
        item,
        ToolOutcome::ScopedFindings(_) | ToolOutcome::Findings(_)
    )));
    assert_final_programs_invoked(&runner.calls());
}

#[test]
fn run_serial_stops_on_environment_error() {
    let tmp = TempDir::new().expect("create tempdir");
    let ctx = setup_final_fixture(&tmp);
    let runner = RecordingRunner::returning(command_output(1, "", "maven compile error"));
    let plan = java_final_serial_plan();

    let outcomes = execute_plan(&plan, &ctx, &runner);

    assert_eq!(outcomes.len(), 1);
    assert_env_error(outcomes[0].clone(), "pit", "maven compile error");
    assert_eq!(runner.calls().len(), 1);
}

fn setup_java_fixture(tmp: &TempDir) -> AdapterContext {
    let root = tmp.path().join("repo");
    let data = tmp.path().join("data");
    let temp = tmp.path().join("temp");
    write_fixture(&root.join("pom.xml"), "<project/>");
    write_fixture(&root.join("target/classpath.txt"), "libs/a.jar");
    write_fixture(&root.join(JAVA_REL_PATH), JAVA_SOURCE);
    write_fixture(&data.join("checkstyle-14.4.0-all.jar"), "stub");
    write_fixture(&data.join("google-java-format-2.0.0-all-deps.jar"), "stub");
    let mut ctx = AdapterContext::new(root, temp, data);
    ctx.diff_scope = Some(single_java_scope());
    ctx
}

const JAVA_REL_PATH: &str = "src/main/java/com/example/App.java";
const JAVA_SOURCE: &str = "package com.example;\nclass App {\n    void run() {}\n}\n";
const SAMPLE_AST: &str = "\
COMPILATION_UNIT -> COMPILATION_UNIT [1:0]
|--CLASS_DEF -> CLASS_DEF [2:0]
|   |--IDENT -> App [2:6]
|   `--OBJBLOCK -> OBJBLOCK [2:10]
|       |--METHOD_DEF -> METHOD_DEF [3:4]
|       |   |--IDENT -> run [3:9]
|       |   `--SLIST -> { [3:15]
|       |       `--RCURLY -> } [3:16]
";

fn write_fixture(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create fixture dir");
    }
    fs::write(path, content).expect("write fixture file");
}

fn single_java_scope() -> DiffScope {
    let range = LineRange::new(3, 3).expect("valid line range");
    let mut scope = DiffScope::new();
    scope
        .insert(JAVA_REL_PATH, FileDiff::Tracked(vec![range]))
        .expect("valid diff scope");
    scope
}

fn plan_step(step: StepSpec) -> PlanStep {
    PlanStep {
        step,
        scope_mode: ScopeMode::ChangedLines,
    }
}

fn java_plan() -> ExecutionPlan {
    ExecutionPlan {
        flow_name: "check".to_owned(),
        diff_scoped: true,
        output_mode: OutputMode::Default,
        format_mode: FormatMode::CheckOnly,
        max_body: None,
        groups: vec![PlanGroup::Serial(vec![
            plan_step(builtin_step("google-java-format")),
            plan_step(builtin_step("checkstyle")),
            plan_step(builtin_step("law-of-demeter")),
        ])],
    }
}

fn mixed_format_and_check_plan() -> ExecutionPlan {
    ExecutionPlan {
        flow_name: "check".to_owned(),
        diff_scoped: true,
        output_mode: OutputMode::Default,
        format_mode: FormatMode::Apply,
        max_body: None,
        groups: vec![
            PlanGroup::Parallel(vec![
                plan_step(builtin_step("rustfmt")),
                plan_step(builtin_step("clippy")),
                plan_step(custom_argv_step("custom", &["custom-tool"], ".")),
            ]),
            PlanGroup::Serial(vec![
                plan_step(builtin_step("checkstyle")),
                plan_step(builtin_step("google-java-format")),
                plan_step(builtin_step("law-of-demeter")),
            ]),
        ],
    }
}

fn java_stub_response(
    spec: &CommandSpec,
) -> Result<check_it_platform::CommandOutput, PlatformError> {
    if spec.program == "law-of-demeter" {
        return Ok(command_output(0, "", ""));
    }
    let args: Vec<std::borrow::Cow<'_, str>> =
        spec.args.iter().map(|arg| arg.to_string_lossy()).collect();
    if args.iter().any(|arg| arg == "-t") {
        return Ok(command_output(0, SAMPLE_AST, ""));
    }
    if args.iter().any(|arg| arg.contains("google-java-format")) {
        return Ok(command_output(0, JAVA_SOURCE, ""));
    }
    Ok(command_output(0, "", ""))
}

fn has_arg_containing(spec: &CommandSpec, needle: &str) -> bool {
    spec.args
        .iter()
        .any(|arg| arg.to_string_lossy().contains(needle))
}

fn assert_java_programs_invoked(calls: &[CommandSpec]) {
    let has_fmt = calls
        .iter()
        .any(|spec| has_arg_containing(spec, "google-java-format"));
    let has_cs = calls.iter().any(|spec| {
        has_arg_containing(spec, "checkstyle") && spec.args.iter().any(|arg| arg == "-c")
    });
    let has_lod = calls.iter().any(|spec| spec.program == "law-of-demeter");
    assert!(has_fmt, "missing google-java-format call: {calls:?}");
    assert!(has_cs, "missing checkstyle call: {calls:?}");
    assert!(has_lod, "missing law-of-demeter call: {calls:?}");
}

fn assert_only_format_apply_calls(calls: &[CommandSpec]) {
    assert_eq!(calls.len(), 2, "expected only 2 format calls: {calls:?}");
    assert_eq!(calls[0].program, "cargo");
    assert!(!calls[0].args.iter().any(|arg| arg == "--check"));
    assert_eq!(calls[1].program, "java");
    assert!(calls[1].args.iter().any(|arg| arg == "--replace"));
}

fn custom_argv_step(id: &str, argv: &[&str], working_dir: &str) -> StepSpec {
    StepSpec {
        id: id.to_owned(),
        enabled: true,
        kind: StepKind::Argv(argv.iter().map(|part| (*part).to_owned()).collect()),
        args: Vec::new(),
        requires: Vec::new(),
        env: BTreeMap::from([("MODE".to_owned(), "ci".to_owned())]),
        working_dir: Some(working_dir.to_owned()),
        timeout_secs: None,
        origin: LayerOrigin::Project,
    }
}

fn parallel_plan(names: &[&str]) -> ExecutionPlan {
    let steps = names
        .iter()
        .map(|name| PlanStep {
            step: custom_argv_step(name, &[name], "."),
            scope_mode: ScopeMode::ChangedLines,
        })
        .collect();
    ExecutionPlan {
        flow_name: "default".to_owned(),
        diff_scoped: true,
        output_mode: OutputMode::Default,
        format_mode: FormatMode::CheckOnly,
        max_body: None,
        groups: vec![PlanGroup::Parallel(steps)],
    }
}

fn run_gated_step(
    spec: &CommandSpec,
    gate: &(Mutex<bool>, Condvar),
) -> Result<check_it_platform::CommandOutput, PlatformError> {
    let (lock, cvar) = gate;
    if spec.program == "first" {
        let guard = lock.lock().unwrap_or_else(|poison| poison.into_inner());
        let (done, _) = cvar
            .wait_timeout_while(guard, Duration::from_secs(2), |ready| !*ready)
            .expect("condvar wait");
        assert!(*done, "second step did not complete before first timed out");
        return Ok(command_output(1, "first-msg", ""));
    }
    let mut guard = lock.lock().unwrap_or_else(|poison| poison.into_inner());
    *guard = true;
    cvar.notify_all();
    Ok(command_output(1, "second-msg", ""))
}

fn assert_single_custom_finding(outcome: ToolOutcome) {
    let ToolOutcome::Findings(findings) = outcome else {
        panic!("expected single finding, got {outcome:?}");
    };
    assert_eq!(findings.len(), 1);
    let finding = &findings[0];
    assert_eq!(finding.tool, "policy");
    assert_eq!(finding.rule, "policy");
    assert_eq!(finding.severity, Severity::Error);
    assert_eq!(finding.kind, FindingKind::Rule);
    assert_eq!(finding.location.path(), "crates/app");
    assert_eq!(finding.message, "rule violated");
}

fn assert_custom_call_env_and_cwd(runner: &RecordingRunner) {
    let calls = runner.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].cwd, Some(PathBuf::from("/repo/crates/app")));
    assert_eq!(
        calls[0].env.get(std::ffi::OsStr::new("MODE")),
        Some(&std::ffi::OsString::from("ci"))
    );
}

fn assert_custom_env_errors(step: &StepSpec, ctx: &check_it_adapters::AdapterContext) {
    let two_runner = RecordingRunner::returning(command_output(2, "", "bad flag"));
    let signal_runner = RecordingRunner::failing(|| PlatformError::TerminatedBySignal {
        program: "check-policy".to_owned(),
    });
    assert_env_error(
        run_custom_step(step, ctx, &two_runner),
        "policy",
        "bad flag",
    );
    assert_env_error(
        run_custom_step(step, ctx, &signal_runner),
        "policy",
        "signal",
    );
}

fn extract_finding_message(outcome: &ToolOutcome) -> &str {
    match outcome {
        ToolOutcome::Findings(items) | ToolOutcome::ScopedFindings(items) => items
            .first()
            .map(|f| f.message.as_str())
            .expect("expected finding"),
        ToolOutcome::EnvironmentError { message, .. } => panic!("unexpected env error: {message}"),
    }
}

fn setup_final_fixture(tmp: &TempDir) -> AdapterContext {
    let mut ctx = setup_java_fixture(tmp);
    write_fixture(
        &ctx.data_dir
            .join("error_prone_core-2.52.0-with-dependencies.jar"),
        "stub",
    );
    write_fixture(
        &ctx.data_dir.join("dataflow-errorprone-3.41.0-eisop1.jar"),
        "stub",
    );
    write_fixture(&ctx.data_dir.join("pitest-junit5-plugin-1.2.3.jar"), "stub");
    write_fixture(&ctx.workspace_root.join("src/lib.rs"), "pub fn ok() {}\n");
    let mut scope = single_java_scope();
    scope
        .insert("src/lib.rs", FileDiff::WholeFile)
        .expect("insert rust file");
    ctx.diff_scope = Some(scope);
    ctx
}

fn final_plan() -> ExecutionPlan {
    ExecutionPlan {
        flow_name: "final".to_owned(),
        diff_scoped: true,
        output_mode: OutputMode::Default,
        format_mode: FormatMode::CheckOnly,
        max_body: None,
        groups: vec![PlanGroup::Serial(vec![
            plan_step(builtin_step("cargo-mutants")),
            plan_step(builtin_step("pit")),
            plan_step(builtin_step("error-prone")),
        ])],
    }
}

fn java_final_serial_plan() -> ExecutionPlan {
    ExecutionPlan {
        flow_name: "final".to_owned(),
        diff_scoped: true,
        output_mode: OutputMode::Default,
        format_mode: FormatMode::CheckOnly,
        max_body: None,
        groups: vec![PlanGroup::Serial(vec![
            plan_step(builtin_step("pit")),
            plan_step(builtin_step("error-prone")),
        ])],
    }
}

fn final_stub_response(
    spec: &CommandSpec,
) -> Result<check_it_platform::CommandOutput, PlatformError> {
    if spec.program == "mvn" {
        let report = spec
            .cwd
            .as_ref()
            .expect("cwd")
            .join("target/pit-reports/mutations.xml");
        write_fixture(&report, "<mutations/>");
    }
    Ok(command_output(0, "", ""))
}

fn assert_final_programs_invoked(calls: &[CommandSpec]) {
    let has_cargo = calls.iter().any(|spec| spec.program == "cargo");
    let has_mvn = calls.iter().any(|spec| spec.program == "mvn");
    let has_javac = calls.iter().any(|spec| spec.program == "javac");
    assert!(has_cargo, "missing cargo call: {calls:?}");
    assert!(has_mvn, "missing mvn call: {calls:?}");
    assert!(has_javac, "missing javac call: {calls:?}");
}
