mod common;

use std::fs;
use std::path::{Path, PathBuf};

use check_it_adapters::AdapterContext;
use check_it_adapters::law_of_demeter::run_law_of_demeter;
use check_it_core::{
    DiffScope, FileDiff, Finding, FindingKind, LineRange, PlanStep, ScopeMode, Severity,
    ToolOutcome,
};
use check_it_platform::{CommandSpec, PlatformError};
use common::{RecordingRunner, assert_env_error, builtin_step, command_output};
use tempfile::TempDir;

const MAIN_FILE: &str = "src/main/java/com/acme/Order.java";

const RECORD_HEADER_AST: &str = "\
COMPILATION_UNIT -> COMPILATION_UNIT [1:0]
|--RECORD_DEF -> RECORD_DEF [3:0]
|   |--IDENT -> Order [3:7]
|   |--RECORD_COMPONENTS -> ( [3:12]
|   |   `--RPAREN -> ) [3:24]
|   `--OBJBLOCK -> OBJBLOCK [3:26]
|       `--METHOD_DEF -> METHOD_DEF [5:4]
|           |--IDENT -> total [5:16]
|           `--SLIST -> { [5:24]
|               `--RCURLY -> } [8:4]
";

const VIOLATION_OUTPUT: &str = "\
src/main/java/com/acme/Order.java:7  total  a.b().c()  Violation: chain depth 2
Summary:
  1 violation
";

fn setup_maven_ctx(tmp: &TempDir, scope: DiffScope) -> (PathBuf, AdapterContext) {
    let root = tmp.path().join("repo");
    fs::create_dir_all(&root).expect("create repo");
    fs::write(root.join("pom.xml"), b"<project/>").expect("write pom");
    let jar = tmp.path().join("checkstyle.jar");
    fs::write(&jar, b"jar").expect("write jar");
    let mut ctx = AdapterContext::new(root, tmp.path().join("tmp"), tmp.path().join("data"));
    ctx.diff_scope = Some(scope);
    (jar, ctx)
}

fn lod_step(jar: &Path, scope_mode: ScopeMode) -> PlanStep {
    let mut step = builtin_step("law-of-demeter");
    step.env.insert(
        "CHECKSTYLE_JAR".to_owned(),
        jar.to_string_lossy().into_owned(),
    );
    PlanStep { step, scope_mode }
}

fn scope_with(path: &str, diff: FileDiff) -> DiffScope {
    let mut scope = DiffScope::new();
    scope.insert(path, diff).expect("insert scope");
    scope
}

fn args_of(spec: &CommandSpec) -> Vec<String> {
    spec.args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

fn unwrap_scoped(outcome: ToolOutcome) -> Vec<Finding> {
    let ToolOutcome::ScopedFindings(findings) = outcome else {
        panic!("expected scoped findings, got {outcome:?}");
    };
    findings
}

fn write_classpath_file(root: &Path) {
    let target = root.join("target");
    fs::create_dir_all(&target).expect("create target");
    fs::write(target.join("classpath.txt"), b"/jars/a.jar").expect("write cp");
}

#[test]
fn skips_lod_when_not_maven_or_no_changed_main_methods() {
    let tmp = TempDir::new().expect("tempdir");
    let root = tmp.path().join("plain");
    fs::create_dir_all(&root).expect("create plain");
    let jar = tmp.path().join("checkstyle.jar");
    fs::write(&jar, b"jar").expect("write jar");
    let mut non_maven = AdapterContext::new(root, tmp.path().join("t"), tmp.path().join("d"));
    non_maven.diff_scope = Some(scope_with(MAIN_FILE, FileDiff::WholeFile));
    let runner = RecordingRunner::returning(command_output(0, RECORD_HEADER_AST, ""));
    let step = lod_step(&jar, ScopeMode::WholeFile);
    assert_eq!(
        unwrap_scoped(run_law_of_demeter(&step, &non_maven, &runner)),
        vec![]
    );

    let line = LineRange::new(3, 3).expect("valid");
    let (jar, maven_ctx) =
        setup_maven_ctx(&tmp, scope_with(MAIN_FILE, FileDiff::Tracked(vec![line])));
    let header_step = lod_step(&jar, ScopeMode::ChangedLines);
    assert_eq!(
        unwrap_scoped(run_law_of_demeter(&header_step, &maven_ctx, &runner)),
        vec![]
    );
    assert!(runner.calls().iter().all(|c| c.program != "law-of-demeter"));
}

#[test]
fn skips_mvn_when_classpath_file_already_exists() {
    let tmp = TempDir::new().expect("tempdir");
    let (jar, ctx) = setup_maven_ctx(&tmp, scope_with(MAIN_FILE, FileDiff::WholeFile));
    write_classpath_file(&ctx.workspace_root);
    let runner = RecordingRunner::returning(command_output(0, "", ""));

    let outcome = run_law_of_demeter(&lod_step(&jar, ScopeMode::WholeFile), &ctx, &runner);

    assert_eq!(unwrap_scoped(outcome), Vec::new());
    let calls = runner.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].program, "law-of-demeter");
    assert_eq!(args_of(&calls[0]), vec!["--only", "com.acme.Order"]);
}

fn mvn_and_lod_runner() -> RecordingRunner {
    RecordingRunner::with_fn(|spec| {
        let prog = spec.program.to_string_lossy();
        match prog.as_ref() {
            "java" => Ok(command_output(0, RECORD_HEADER_AST, "")),
            "mvn" => Ok(command_output(0, "", "")),
            "law-of-demeter" => Ok(command_output(1, VIOLATION_OUTPUT, "")),
            other => panic!("unexpected program: {other}"),
        }
    })
}

#[test]
fn prepares_classpath_once_when_missing_and_parses_violations() {
    let tmp = TempDir::new().expect("tempdir");
    let line = LineRange::new(6, 6).expect("valid");
    let (jar, ctx) = setup_maven_ctx(&tmp, scope_with(MAIN_FILE, FileDiff::Tracked(vec![line])));
    let runner = mvn_and_lod_runner();

    let findings = unwrap_scoped(run_law_of_demeter(
        &lod_step(&jar, ScopeMode::ChangedLines),
        &ctx,
        &runner,
    ));

    let programs: Vec<String> = runner
        .calls()
        .into_iter()
        .map(|c| c.program.to_string_lossy().into_owned())
        .collect();
    assert_eq!(programs, vec!["java", "mvn", "law-of-demeter"]);
    assert_eq!(findings.len(), 1);
    let f = &findings[0];
    assert_eq!(
        (f.tool.as_str(), f.rule.as_str()),
        ("law-of-demeter", "law-of-demeter")
    );
    assert_eq!((f.severity, f.kind), (Severity::Error, FindingKind::Rule));
    assert_eq!((f.location.path(), f.location.line()), (MAIN_FILE, Some(7)));
    assert!(f.message.contains("Violation: chain depth 2"));
}

#[test]
fn returns_environment_error_when_lod_or_mvn_fails() {
    let tmp = TempDir::new().expect("tempdir");
    let (jar, ctx) = setup_maven_ctx(&tmp, scope_with(MAIN_FILE, FileDiff::WholeFile));
    let step = lod_step(&jar, ScopeMode::WholeFile);

    let mvn_fail = RecordingRunner::returning(command_output(1, "", "build failed"));
    assert_env_error(
        run_law_of_demeter(&step, &ctx, &mvn_fail),
        "law-of-demeter",
        "build failed",
    );

    write_classpath_file(&ctx.workspace_root);
    let lod_exit = RecordingRunner::returning(command_output(2, "", "bad classpath"));
    assert_env_error(
        run_law_of_demeter(&step, &ctx, &lod_exit),
        "law-of-demeter",
        "bad classpath",
    );

    let lod_missing = RecordingRunner::failing(|| PlatformError::SpawnNotFound {
        program: "law-of-demeter".to_owned(),
    });
    assert_env_error(
        run_law_of_demeter(&step, &ctx, &lod_missing),
        "law-of-demeter",
        "law-of-demeter",
    );
}
