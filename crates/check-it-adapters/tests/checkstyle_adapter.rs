mod common;

use std::ffi::OsString;
use std::fs;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use check_it_adapters::AdapterContext;
use check_it_adapters::checkstyle::run_checkstyle;
use check_it_core::{DiffScope, FileDiff, Finding, LineRange, PlanStep, ScopeMode, Severity};
use check_it_platform::{CommandSpec, PlatformError};
use common::{
    RecordingRunner, args_of, assert_env_error, builtin_step, command_output,
    unwrap_scoped_findings,
};
use tempfile::TempDir;

const MAIN_FILE: &str = "src/main/java/com/acme/Order.java";
const TEST_FILE: &str = "src/test/java/com/acme/OrderTest.java";

const MAIN_AST: &str = "\
COMPILATION_UNIT -> COMPILATION_UNIT [1:0]
|--CLASS_DEF -> CLASS_DEF [3:0]
|   |--IDENT -> Order [3:6]
|   `--OBJBLOCK -> OBJBLOCK [3:12]
|       |--METHOD_DEF -> METHOD_DEF [5:4]
|       |   |--IDENT -> touched [5:16]
|       |   `--SLIST -> { [5:26]
|       |       `--RCURLY -> } [10:4]
|       `--METHOD_DEF -> METHOD_DEF [12:4]
|           |--IDENT -> untouched [12:16]
|           `--SLIST -> { [12:28]
|               `--RCURLY -> } [16:4]
";

fn setup_jar_and_ctx(tmp: &TempDir, scope: DiffScope) -> (PathBuf, AdapterContext) {
    let root = tmp.path().join("repo");
    fs::create_dir_all(&root).expect("create repo");
    let jar = tmp.path().join("checkstyle.jar");
    fs::write(&jar, b"jar").expect("write jar");
    let mut ctx = AdapterContext::new(root, tmp.path().join("tmp"), tmp.path().join("data"));
    let target_dir = tmp.path().join("target");
    fs::create_dir_all(&target_dir).expect("create target dir");
    ctx.diff_scope = Some(scope);
    ctx.target_dir = Some(target_dir);
    (jar, ctx)
}

fn checkstyle_step(jar: &Path, scope_mode: ScopeMode) -> PlanStep {
    let mut step = builtin_step("checkstyle");
    step.env.insert(
        "CHECKSTYLE_JAR".to_owned(),
        jar.to_string_lossy().into_owned(),
    );
    PlanStep { step, scope_mode }
}

fn scope_with_files(files: &[(&str, FileDiff)]) -> DiffScope {
    let mut scope = DiffScope::new();
    for (path, diff) in files {
        scope.insert(*path, diff.clone()).expect("insert scope");
    }
    scope
}

fn flag_value(spec: &CommandSpec, flag: &str) -> PathBuf {
    let args = args_of(spec);
    let idx = args
        .iter()
        .position(|arg| arg == flag)
        .expect("flag should be present");
    PathBuf::from(OsString::from(&args[idx + 1]))
}

fn summary_of(findings: &[Finding]) -> Vec<(&str, Option<usize>, Severity)> {
    findings
        .iter()
        .map(|f| (f.rule.as_str(), f.location.line(), f.severity))
        .collect()
}

#[test]
fn splits_main_and_test_sources_with_embedded_configs_and_max_body() {
    let tmp = TempDir::new().expect("tempdir");
    let scope = scope_with_files(&[
        (MAIN_FILE, FileDiff::WholeFile),
        (TEST_FILE, FileDiff::WholeFile),
    ]);
    let (jar, mut ctx) = setup_jar_and_ctx(&tmp, scope);
    ctx.max_body = NonZeroUsize::new(12);
    let runner = RecordingRunner::returning(command_output(0, "", ""));

    let outcome = run_checkstyle(&checkstyle_step(&jar, ScopeMode::WholeFile), &ctx, &runner);

    assert_eq!(unwrap_scoped_findings(outcome), Vec::new());
    let calls = runner.calls();
    assert_eq!(calls.len(), 2);
    let main_cfg = fs::read_to_string(flag_value(&calls[0], "-c")).expect("read main cfg");
    let test_cfg = fs::read_to_string(flag_value(&calls[1], "-c")).expect("read test cfg");
    assert!(main_cfg.contains(r#"<property name="max" value="12"/>"#));
    assert!(main_cfg.contains("more than 12 statements"));
    assert!(main_cfg.contains(r#"<property name="id" value="privateBooleanFlagParam"/>"#));
    assert!(main_cfg.contains(r#"<property name="id" value="loneNegativeCondition"/>"#));
    assert!(main_cfg.contains(r#"<property name="id" value="commandReturnsBoolean"/>"#));
    assert!(test_cfg.contains(r#"<property name="id" value="noAssertion"/>"#));
    assert_disjoint_source_args(&calls[0], &calls[1]);
}

fn assert_disjoint_source_args(main_call: &CommandSpec, test_call: &CommandSpec) {
    let main_args = args_of(main_call);
    let test_args = args_of(test_call);
    assert!(main_args.contains(&MAIN_FILE.to_owned()));
    assert!(!main_args.contains(&TEST_FILE.to_owned()));
    assert!(test_args.contains(&TEST_FILE.to_owned()));
    assert!(!test_args.contains(&MAIN_FILE.to_owned()));
}

#[test]
fn passes_optional_suppressions_properties_file_to_checkstyle() {
    let tmp = TempDir::new().expect("tempdir");
    let scope = scope_with_files(&[(MAIN_FILE, FileDiff::WholeFile)]);
    let (jar, ctx) = setup_jar_and_ctx(&tmp, scope);
    let runner = RecordingRunner::returning(command_output(0, "", ""));

    let outcome = run_checkstyle(&checkstyle_step(&jar, ScopeMode::WholeFile), &ctx, &runner);

    assert_eq!(unwrap_scoped_findings(outcome), Vec::new());
    let props_path = flag_value(&runner.calls()[0], "-p");
    let props = fs::read_to_string(&props_path).expect("read properties");
    let expected = ctx
        .workspace_root
        .join("java-check-suppressions.xml")
        .to_string_lossy()
        .replace('\\', "/");
    assert_eq!(props, format!("java-check.suppressions={expected}\n"));
    assert!(props_path.starts_with(tmp.path().join("target/check-it")));
}

fn checkstyle_sample_output(root: &Path) -> String {
    let abs = root.join(MAIN_FILE).to_string_lossy().into_owned();
    format!(
        "[ERROR] {abs}:3:1: Class too large [classSize]\n\
         [WARN] {abs}:7:5: Method too long [methodLengthWarning]\n\
         [ERROR] {abs}:14:5: Ignored untouched [negativeCondition]\n\
         [ERROR] {abs}:8:5: Fallback rule message\n"
    )
}

fn ast_and_checkstyle_runner(check_out: String) -> RecordingRunner {
    RecordingRunner::with_fn(move |spec| {
        if args_of(spec).iter().any(|a| a == "-t") {
            Ok(command_output(0, MAIN_AST, ""))
        } else {
            Ok(command_output(1, &check_out, ""))
        }
    })
}

#[test]
fn filters_checkstyle_findings_to_changed_methods_and_class_line_rules() {
    let tmp = TempDir::new().expect("tempdir");
    let line = LineRange::new(7, 7).expect("valid line");
    let scope = scope_with_files(&[(MAIN_FILE, FileDiff::Tracked(vec![line]))]);
    let (jar, ctx) = setup_jar_and_ctx(&tmp, scope);
    let runner = ast_and_checkstyle_runner(checkstyle_sample_output(&ctx.workspace_root));

    let step = checkstyle_step(&jar, ScopeMode::ChangedLines);
    let findings = unwrap_scoped_findings(run_checkstyle(&step, &ctx, &runner));

    assert_eq!(
        summary_of(&findings),
        vec![
            ("classSize", Some(3), Severity::Error),
            ("methodLengthWarning", Some(7), Severity::Warning),
            ("checkstyle", Some(8), Severity::Error),
        ]
    );
}

#[test]
fn returns_environment_error_when_checkstyle_fails_without_errors() {
    let tmp = TempDir::new().expect("tempdir");
    let scope = scope_with_files(&[(MAIN_FILE, FileDiff::WholeFile)]);
    let (jar, ctx) = setup_jar_and_ctx(&tmp, scope);
    let step = checkstyle_step(&jar, ScopeMode::WholeFile);

    let exit_runner = RecordingRunner::returning(command_output(2, "", "invalid xml"));
    assert_env_error(
        run_checkstyle(&step, &ctx, &exit_runner),
        "checkstyle",
        "invalid xml",
    );

    let spawn_runner = RecordingRunner::failing(|| PlatformError::SpawnNotFound {
        program: "java".to_owned(),
    });
    assert_env_error(
        run_checkstyle(&step, &ctx, &spawn_runner),
        "checkstyle",
        "java",
    );
}
