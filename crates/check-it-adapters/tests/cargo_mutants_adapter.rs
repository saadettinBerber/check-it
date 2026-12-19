mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use check_it_adapters::AdapterContext;
use check_it_adapters::cargo_mutants::run_cargo_mutants;
use check_it_core::{
    DiffScope, FileDiff, Finding, FindingKind, LineRange, PlanStep, ScopeMode, Severity,
};
use check_it_platform::{CommandOutput, CommandSpec};
use tempfile::TempDir;

use common::{
    RecordingRunner, args_of, assert_env_error, builtin_step, command_output, context_at,
    unwrap_scoped_findings,
};

const SAMPLE_DIFF: &str = "\
diff --git a/src/lib.rs b/src/lib.rs
index 1111111..2222222 100644
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -1,3 +1,3 @@
 pub fn add(a: i32, b: i32) -> i32 {
-    a - b
+    a + b
 }
";

#[test]
fn runs_baseline_tests_and_maps_missed_mutants_to_warnings() {
    let tmp = TempDir::new().expect("create tempdir");
    let ctx = setup_workspace(&tmp, Some("origin/main"));
    let check_it_dir = ctx
        .target_dir
        .as_ref()
        .expect("target dir")
        .join("check-it");
    seed_stale_mutants_out(&check_it_dir);
    let runner = RecordingRunner::with_fn(move |spec| respond_with_missed(spec, &check_it_dir));

    let findings = unwrap_scoped_findings(run_cargo_mutants(&mutants_step(), &ctx, &runner));

    assert_missed_mutant_findings(&findings);
    assert_baseline_and_mutants_calls(&runner.calls(), "origin/main");
    assert_no_temp_diff_leftovers(&ctx);
}

#[test]
fn returns_env_error_and_writes_log_when_baseline_tests_fail() {
    let tmp = TempDir::new().expect("create tempdir");
    let ctx = setup_workspace(&tmp, None);
    let runner = RecordingRunner::returning(command_output(101, "running 1 test", "test failed"));

    let outcome = run_cargo_mutants(&mutants_step(), &ctx, &runner);

    assert_env_error(outcome, "cargo-mutants", "test failed");
    assert_eq!(runner.calls().len(), 1);
    let log = read_log(&ctx, "rust-final.log");
    assert!(log.contains("running 1 test") && log.contains("test failed"));
}

#[test]
fn builds_synthetic_untracked_diff_without_dev_null() {
    let tmp = TempDir::new().expect("create tempdir");
    let mut ctx = setup_workspace(&tmp, None);
    write_file(
        &ctx.workspace_root.join("src/new_mod.rs"),
        "pub fn f() -> u8 {\n    1\n}\n",
    );
    ctx.diff_scope = Some(whole_file_scope("src/new_mod.rs"));
    let captured = Arc::new(Mutex::new(String::new()));
    let runner = capturing_runner(Arc::clone(&captured));

    let findings = unwrap_scoped_findings(run_cargo_mutants(&mutants_step(), &ctx, &runner));

    assert!(findings.is_empty());
    assert_no_git_no_index_call(&runner.calls());
    assert_synthetic_diff_content(&captured.lock().expect("lock diff"));
}

#[test]
fn handles_mutants_exit_codes_zero_two_three_and_failures() {
    for code in [0, 2, 3] {
        let tmp = TempDir::new().expect("create tempdir");
        let ctx = setup_workspace(&tmp, None);
        let runner = RecordingRunner::with_fn(move |spec| respond_with_code(spec, code));
        let findings = unwrap_scoped_findings(run_cargo_mutants(&mutants_step(), &ctx, &runner));
        assert!(
            findings.is_empty(),
            "expected empty findings on exit {code}"
        );
    }
    assert_mutants_failure_writes_log(4, "mutants crashed");
}

fn assert_mutants_failure_writes_log(exit_code: i32, stderr: &str) {
    let tmp = TempDir::new().expect("create tempdir");
    let ctx = setup_workspace(&tmp, None);
    let stderr_owned = stderr.to_owned();
    let runner = RecordingRunner::with_fn(move |spec| {
        if is_mutants_call(spec) {
            return Ok(command_output(exit_code, "out detail", &stderr_owned));
        }
        Ok(default_non_mutants_response(spec))
    });
    assert_env_error(
        run_cargo_mutants(&mutants_step(), &ctx, &runner),
        "cargo-mutants",
        stderr,
    );
    assert!(read_log(&ctx, "rust-final.log").contains("out detail"));
}

fn setup_workspace(tmp: &TempDir, diff_base: Option<&str>) -> AdapterContext {
    let root = tmp.path().join("repo");
    let target = root.join("target");
    let temp = tmp.path().join("temp");
    fs::create_dir_all(&target).expect("create target dir");
    write_file(&root.join("Cargo.toml"), "[package]\nname = \"demo\"\n");
    write_file(
        &root.join("src/lib.rs"),
        "pub fn add(a: i32, b: i32) -> i32 { a + b }\n",
    );
    let mut ctx = context_at(root, temp);
    ctx.target_dir = Some(target);
    ctx.diff_base = diff_base.map(str::to_owned);
    ctx.diff_scope = Some(tracked_scope("src/lib.rs"));
    ctx
}

fn mutants_step() -> PlanStep {
    PlanStep {
        step: builtin_step("cargo-mutants"),
        scope_mode: ScopeMode::ChangedLines,
    }
}

fn tracked_scope(path: &str) -> DiffScope {
    let mut scope = DiffScope::new();
    scope
        .insert(
            path,
            FileDiff::Tracked(vec![LineRange::new(2, 2).expect("range")]),
        )
        .expect("insert");
    scope
}

fn whole_file_scope(path: &str) -> DiffScope {
    let mut scope = DiffScope::new();
    scope.insert(path, FileDiff::WholeFile).expect("insert");
    scope
}

fn seed_stale_mutants_out(check_it_dir: &Path) {
    write_file(
        &check_it_dir.join("mutants.out/missed.txt"),
        "src/old.rs:1:1: stale\n",
    );
}

fn respond_with_missed(
    spec: &CommandSpec,
    check_it_dir: &Path,
) -> Result<CommandOutput, check_it_platform::PlatformError> {
    if is_mutants_call(spec) {
        let missed = check_it_dir.join("mutants.out/missed.txt");
        assert!(
            !missed.exists(),
            "stale mutants.out must be cleared before run"
        );
        write_file(
            &missed,
            "src/lib.rs:2:5: replace + with - in add\nsrc/lib.rs:2:5: replace + with * in add\n",
        );
        return Ok(command_output(2, "", ""));
    }
    Ok(default_non_mutants_response(spec))
}

fn respond_with_code(
    spec: &CommandSpec,
    code: i32,
) -> Result<CommandOutput, check_it_platform::PlatformError> {
    if is_mutants_call(spec) {
        return Ok(command_output(code, "", ""));
    }
    Ok(default_non_mutants_response(spec))
}

fn capturing_runner(captured: Arc<Mutex<String>>) -> RecordingRunner {
    RecordingRunner::with_fn(move |spec| {
        if spec.program == "git" {
            return Ok(command_output(0, "", ""));
        }
        if is_mutants_call(spec) {
            let diff_path = flag_value(spec, "--in-diff").expect("--in-diff arg");
            *captured.lock().expect("lock diff") =
                fs::read_to_string(diff_path).expect("read diff");
            return Ok(command_output(0, "", ""));
        }
        Ok(command_output(0, "", ""))
    })
}

fn default_non_mutants_response(spec: &CommandSpec) -> CommandOutput {
    if spec.program == "git" {
        return command_output(0, SAMPLE_DIFF, "");
    }
    command_output(0, "", "")
}

fn is_mutants_call(spec: &CommandSpec) -> bool {
    spec.program == "cargo" && spec.args.first().is_some_and(|arg| arg == "mutants")
}

fn flag_value(spec: &CommandSpec, flag: &str) -> Option<PathBuf> {
    let args = args_of(spec);
    let idx = args.iter().position(|arg| arg == flag)?;
    args.get(idx + 1).map(PathBuf::from)
}

fn assert_missed_mutant_findings(findings: &[Finding]) {
    assert_eq!(findings.len(), 2);
    assert_eq!(findings[0].tool, "cargo-mutants");
    assert_eq!(findings[0].rule, "cargo-mutants");
    assert_eq!(findings[0].severity, Severity::Warning);
    assert_eq!(findings[0].kind, FindingKind::Rule);
    assert_eq!(findings[0].location.path(), "src/lib.rs");
    assert_eq!(findings[0].location.line(), Some(2));
    assert!(findings[0].message.contains("replace + with - in add"));
}

fn assert_baseline_and_mutants_calls(calls: &[CommandSpec], expected_base: &str) {
    assert_eq!(calls.len(), 3);
    assert_eq!(args_of(&calls[0]), vec!["test", "--workspace"]);
    let git_args = args_of(&calls[1]);
    assert!(git_args.contains(&expected_base.to_owned()));
    assert!(git_args.contains(&"--relative".to_owned()));
    assert!(git_args.contains(&"--no-renames".to_owned()));
    assert!(git_args.contains(&"--diff-filter=d".to_owned()));
    let mutant_args = args_of(&calls[2]);
    assert!(mutant_args.contains(&"--in-diff".to_owned()));
    assert!(mutant_args.contains(&"--output".to_owned()));
    assert!(mutant_args.contains(&"--colors".to_owned()));
    assert!(mutant_args.contains(&"never".to_owned()));
}

fn assert_no_git_no_index_call(calls: &[CommandSpec]) {
    for spec in calls.iter().filter(|spec| spec.program == "git") {
        let args = args_of(spec);
        assert!(
            !args
                .iter()
                .any(|arg| arg == "--no-index" || arg == "/dev/null")
        );
    }
}

fn assert_synthetic_diff_content(diff: &str) {
    assert!(diff.contains("diff --git a/src/new_mod.rs b/src/new_mod.rs"));
    assert!(diff.contains("new file mode 100644"));
    assert!(diff.contains("@@ -0,0 +1,3 @@"));
    assert!(diff.contains("+pub fn f() -> u8 {"));
    assert!(diff.contains("+    1"));
}

fn assert_no_temp_diff_leftovers(ctx: &AdapterContext) {
    let dir = ctx
        .target_dir
        .as_ref()
        .expect("target dir")
        .join("check-it");
    for entry in fs::read_dir(dir).expect("read check-it dir") {
        let name = entry.expect("entry").file_name();
        assert!(!name.to_string_lossy().ends_with(".diff"));
    }
}

fn read_log(ctx: &AdapterContext, file_name: &str) -> String {
    let path = ctx
        .target_dir
        .as_ref()
        .expect("target dir")
        .join("check-it")
        .join(file_name);
    fs::read_to_string(path).expect("read log file")
}

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, content).expect("write fixture file");
}
