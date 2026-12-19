mod common;

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::Path;

use check_it_adapters::java_format::run_java_format;
use check_it_core::{
    DiffScope, FileDiff, Finding, FindingKind, FormatMode, LineRange, PlanStep, ScopeMode,
    Severity, ToolOutcome,
};
use check_it_platform::{CommandSpec, PlatformError};
use tempfile::TempDir;

use common::{RecordingRunner, assert_env_error, builtin_step, command_output, context_at};

const JAR_NAME: &str = "google-java-format-2.0.0-all-deps.jar";

#[test]
fn filters_changed_java_sources_and_formats_line_ranges() {
    let temp = TempDir::new().expect("tempdir");
    let (ctx, jar_path) = setup_java_context(&temp, &mixed_diff_scope());
    let files = [
        "modules/core/src/main/java/Core.java",
        "src/main/java/App.java",
        "src/test/java/AppTest.java",
    ];
    for rel in files {
        write_file(&ctx.workspace_root.join(rel), "class X {}\n");
    }
    let runner = RecordingRunner::returning(command_output(0, "class X {}\n", ""));
    let plan_step =
        java_format_step_with_env(ScopeMode::ChangedLines, "JAVA_TOOL_OPTIONS", "-Xmx128m");

    let outcome = run_java_format(&plan_step, &ctx, &runner);

    assert_eq!(outcome, ToolOutcome::ScopedFindings(Vec::new()));
    let calls = runner.calls();
    assert_filtered_targets(&calls, &files);
    assert_java_call_contract(&calls, &ctx.workspace_root, &jar_path);
}

#[test]
fn reports_changed_lines_without_external_diff_tool() {
    let temp = TempDir::new().expect("tempdir");
    let mut scope = DiffScope::new();
    scope
        .insert(r"src\main\java\App.java", FileDiff::WholeFile)
        .expect("insert windows path");
    let (ctx, _) = setup_java_context(&temp, &scope);
    let original = "package demo;\r\n\r\nclass App {\r\n  int x = 1;\r\n}\r\n";
    let identical_lf = "package demo;\n\nclass App {\n  int x = 1;\n}\n";
    let reformatted_lf = "package demo;\n\nclass App {\n    int x = 1;\n}\n";
    write_file(&ctx.workspace_root.join("src/main/java/App.java"), original);
    let step = java_format_step(ScopeMode::WholeFile);
    let same_runner = RecordingRunner::returning(command_output(0, identical_lf, ""));
    let diff_runner = RecordingRunner::returning(command_output(0, reformatted_lf, ""));

    let same_outcome = run_java_format(&step, &ctx, &same_runner);
    let findings = unwrap_scoped_findings(run_java_format(&step, &ctx, &diff_runner));

    assert_eq!(same_outcome, ToolOutcome::ScopedFindings(Vec::new()));
    assert_format_finding(&findings, "src/main/java/App.java", 4);
}

#[test]
fn returns_environment_error_when_formatter_jar_is_missing() {
    let temp = TempDir::new().expect("tempdir");
    let workspace = temp.path().join("repo");
    let mut ctx = context_at(workspace, temp.path().join("tmp"));
    let mut scope = DiffScope::new();
    scope
        .insert("src/main/java/App.java", FileDiff::WholeFile)
        .expect("insert java file");
    ctx.diff_scope = Some(scope);
    let runner = RecordingRunner::returning(command_output(0, "", ""));

    let outcome = run_java_format(&java_format_step(ScopeMode::WholeFile), &ctx, &runner);

    assert_env_error(outcome, "google-java-format", JAR_NAME);
    assert!(runner.calls().is_empty());
}

#[test]
fn passes_replace_flag_in_format_apply_mode() {
    let temp = TempDir::new().expect("tempdir");
    let scope = single_java_scope("src/main/java/App.java");
    let (mut ctx, jar_path) = setup_java_context(&temp, &scope);
    ctx.format_mode = FormatMode::Apply;
    let runner = RecordingRunner::returning(command_output(0, "", ""));

    let outcome = run_java_format(&java_format_step(ScopeMode::WholeFile), &ctx, &runner);

    assert_eq!(outcome, ToolOutcome::ScopedFindings(Vec::new()));
    let calls = runner.calls();
    assert_eq!(calls.len(), 1);
    assert_java_exports_and_flags(&calls[0].args, &jar_path);
    assert!(has_flag(&calls[0].args, "--replace"));
}

#[test]
fn returns_environment_error_when_java_formatter_exits_nonzero() {
    let temp = TempDir::new().expect("tempdir");
    let scope = single_java_scope("src/main/java/App.java");
    let (mut ctx, _) = setup_java_context(&temp, &scope);
    let step = java_format_step(ScopeMode::WholeFile);
    let failing = RecordingRunner::returning(command_output(2, "", "syntax error"));
    let missing = RecordingRunner::failing(|| PlatformError::SpawnNotFound {
        program: "java".to_owned(),
    });

    assert_env_error(
        run_java_format(&step, &ctx, &failing),
        "google-java-format",
        "syntax error",
    );
    ctx.format_mode = FormatMode::Apply;
    assert_env_error(
        run_java_format(&step, &ctx, &failing),
        "google-java-format",
        "syntax error",
    );
    assert_env_error(
        run_java_format(&step, &ctx, &missing),
        "google-java-format",
        "not found",
    );
}

fn single_java_scope(path: &str) -> DiffScope {
    let mut scope = DiffScope::new();
    scope.insert(path, FileDiff::WholeFile).expect("insert");
    scope
}

fn setup_java_context(
    temp: &TempDir,
    scope: &DiffScope,
) -> (check_it_adapters::AdapterContext, std::path::PathBuf) {
    let workspace = temp.path().join("repo");
    let mut ctx = context_at(workspace, temp.path().join("tmp"));
    let jar_path = ctx.data_dir.join(JAR_NAME);
    write_file(&jar_path, "stub-jar");
    ctx.diff_scope = Some(scope.clone());
    (ctx, jar_path)
}

fn java_format_step(scope_mode: ScopeMode) -> PlanStep {
    PlanStep {
        step: builtin_step("google-java-format"),
        scope_mode,
    }
}

fn java_format_step_with_env(scope_mode: ScopeMode, key: &str, value: &str) -> PlanStep {
    let mut plan_step = java_format_step(scope_mode);
    plan_step.step.env.insert(key.to_owned(), value.to_owned());
    plan_step
}

fn assert_java_call_contract(calls: &[CommandSpec], workspace: &Path, jar_path: &Path) {
    assert_java_exports_and_flags(&calls[0].args, jar_path);
    assert_eq!(calls[0].cwd, Some(workspace.to_path_buf()));
    assert_eq!(
        calls[0].env.get(OsStr::new("JAVA_TOOL_OPTIONS")),
        Some(&OsString::from("-Xmx128m"))
    );
    assert!(!has_flag(&calls[0].args, "--lines"));
    assert_line_ranges(&calls[1].args, &["2:6", "10:12"]);
    assert!(!has_flag(&calls[2].args, "--lines"));
    assert!(!has_flag(&calls[1].args, "--replace"));
}

fn mixed_diff_scope() -> DiffScope {
    let mut scope = DiffScope::new();
    let ranges = vec![
        LineRange::new(10, 12).expect("range"),
        LineRange::new(2, 4).expect("range"),
        LineRange::new(5, 6).expect("range"),
    ];
    let entries = [
        ("src/main/java/App.java", FileDiff::Tracked(ranges)),
        ("src/test/java/AppTest.java", FileDiff::WholeFile),
        ("src/main/java/pkg/package-info.java", FileDiff::WholeFile),
        ("src/main/java/module-info.java", FileDiff::WholeFile),
        ("src/main/resources/app.properties", FileDiff::WholeFile),
        ("generated/Main.java", FileDiff::WholeFile),
        ("modules/core/src/main/java/Core.java", FileDiff::WholeFile),
    ];
    for (path, diff) in entries {
        scope.insert(path, diff).expect("insert diff entry");
    }
    scope
}

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, content).expect("write fixture file");
}

fn assert_filtered_targets(calls: &[CommandSpec], expected: &[&str]) {
    let targets: Vec<String> = calls
        .iter()
        .filter_map(|call| call.args.last())
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(targets, expected);
    assert!(calls.iter().all(|call| call.program == "java"));
}

fn assert_java_exports_and_flags(args: &[OsString], jar_path: &Path) {
    for pkg in ["api", "code", "file", "parser", "tree", "util"] {
        let flag = format!("--add-exports=jdk.compiler/com.sun.tools.javac.{pkg}=ALL-UNNAMED");
        assert!(has_flag(args, &flag), "missing {flag} in {args:?}");
    }
    let jar_str = jar_path.to_string_lossy();
    assert!(has_flag(args, "-jar"));
    assert!(has_flag(args, &jar_str));
    assert!(has_flag(args, "--aosp"));
    assert!(has_flag(args, "--skip-sorting-imports"));
    assert!(has_flag(args, "--skip-removing-unused-imports"));
}

fn has_flag(args: &[OsString], flag: &str) -> bool {
    args.iter().any(|arg| arg == flag)
}

fn assert_line_ranges(args: &[OsString], expected: &[&str]) {
    let mut actual = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--lines" {
            let value = iter.next().expect("--lines must have value");
            actual.push(value.to_string_lossy().into_owned());
        }
    }
    assert_eq!(actual, expected);
}

fn assert_format_finding(findings: &[Finding], path: &str, line: usize) {
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool, "google-java-format");
    assert_eq!(findings[0].rule, "format");
    assert_eq!(findings[0].kind, FindingKind::Format);
    assert_eq!(findings[0].severity, Severity::Error);
    assert_eq!(findings[0].location.path(), path);
    assert_eq!(findings[0].location.line(), Some(line));
}

fn unwrap_scoped_findings(outcome: ToolOutcome) -> Vec<Finding> {
    let ToolOutcome::ScopedFindings(findings) = outcome else {
        panic!("expected scoped findings, got {outcome:?}");
    };
    findings
}
