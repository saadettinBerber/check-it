mod common;

use std::ffi::OsStr;
use std::fs;

use check_it_adapters::AdapterContext;
use check_it_adapters::clean_sensor::run_clean_sensor;
use check_it_core::{DiffScope, FileDiff, FindingKind, LineRange, PlanStep, ScopeMode, Severity};
use check_it_platform::PlatformError;
use common::{
    RecordingRunner, args_of, assert_env_error, builtin_step, command_output,
    unwrap_scoped_findings,
};
use tempfile::TempDir;

const ORDER_FILE: &str = "src/main/java/example/Order.java";
const CUSTOMER_TEST_FILE: &str = "src/test/java/example/CustomerTest.java";

const CLEAN_JSON: &str = r#"{
  "schema_version": 1,
  "checked_files": 1,
  "checked_methods": 2,
  "exit_code": 0,
  "findings": [],
  "suppressed": [],
  "unneeded_suppressions": [],
  "invalid_suppressions": [],
  "errors": []
}"#;

const MIXED_JSON: &str = r#"{
  "schema_version": 1,
  "checked_files": 1,
  "checked_methods": 2,
  "exit_code": 1,
  "findings": [
    {
      "rule": "threshold_compression",
      "severity": "error",
      "lens": "smells-clean",
      "file": "src/main/java/example/Order.java",
      "line": 0,
      "class": "example.Order",
      "message": "class exceeds complexity threshold"
    },
    {
      "rule": "hidden_side_effect",
      "severity": "warning",
      "lens": "naming-clean",
      "file": "src/main/java/example/Order.java",
      "line": 14,
      "class": "example.Order",
      "method": "total",
      "message": "mutates wallet balance"
    }
  ],
  "suppressed": [
    {
      "rule": "feature_envy",
      "severity": "warning",
      "lens": "demeter-clean",
      "file": "src/main/java/example/Order.java",
      "line": 22,
      "class": "example.Order",
      "method": "discount",
      "envied": "example.Customer",
      "foreign_members": 3,
      "own_members": 0,
      "message": "suppressed feature envy"
    }
  ],
  "unneeded_suppressions": [
    {
      "file": "src/main/java/example/Order.java",
      "line": 30,
      "class": "example.Order",
      "method": "label",
      "message": "unneeded suppression"
    }
  ],
  "invalid_suppressions": [
    {
      "file": "src/main/java/example/Order.java",
      "line": 1,
      "class": "example.Order",
      "message": "invalid suppression"
    }
  ],
  "errors": [
    {
      "file": "src/main/java/example/Customer.java",
      "message": "partial parse issue"
    }
  ]
}"#;

const WRONG_SCHEMA_JSON: &str = r#"{
  "schema_version": 2,
  "checked_files": 0,
  "checked_methods": 0,
  "exit_code": 0,
  "findings": [],
  "suppressed": [],
  "unneeded_suppressions": [],
  "invalid_suppressions": [],
  "errors": []
}"#;

fn setup_maven_ctx(tmp: &TempDir, scope: DiffScope) -> AdapterContext {
    let root = tmp.path().join("repo");
    fs::create_dir_all(&root).expect("create repo");
    fs::write(root.join("pom.xml"), b"<project/>").expect("write pom");
    let mut ctx = AdapterContext::new(root, tmp.path().join("tmp"), tmp.path().join("data"));
    ctx.diff_scope = Some(scope);
    ctx
}

fn scope_with(path: &str, diff: FileDiff) -> DiffScope {
    let mut scope = DiffScope::new();
    scope.insert(path, diff).expect("insert scope");
    scope
}

fn sensor_step(scope_mode: ScopeMode) -> PlanStep {
    let mut step = builtin_step("clean-sensor");
    step.env
        .insert("SENSOR_MODE".to_owned(), "strict".to_owned());
    PlanStep { step, scope_mode }
}

#[test]
fn skips_when_no_pom_or_no_main_java_files() {
    let tmp = TempDir::new().expect("tempdir");
    let plain_root = tmp.path().join("plain");
    fs::create_dir_all(&plain_root).expect("create plain");
    let mut no_pom_ctx =
        AdapterContext::new(plain_root, tmp.path().join("t"), tmp.path().join("d"));
    no_pom_ctx.diff_scope = Some(scope_with(ORDER_FILE, FileDiff::WholeFile));

    let test_only_ctx = setup_maven_ctx(&tmp, scope_with(CUSTOMER_TEST_FILE, FileDiff::WholeFile));
    let runner = RecordingRunner::returning(command_output(0, CLEAN_JSON, ""));
    let step = sensor_step(ScopeMode::ChangedLines);

    assert_eq!(
        unwrap_scoped_findings(run_clean_sensor(&step, &no_pom_ctx, &runner)),
        Vec::new()
    );
    assert_eq!(
        unwrap_scoped_findings(run_clean_sensor(&step, &test_only_ctx, &runner)),
        Vec::new()
    );
    assert!(runner.calls().is_empty());
}

#[test]
fn returns_empty_scoped_findings_on_clean_json_and_forwards_env() {
    let tmp = TempDir::new().expect("tempdir");
    let line = LineRange::new(5, 5).expect("valid line");
    let ctx = setup_maven_ctx(&tmp, scope_with(ORDER_FILE, FileDiff::Tracked(vec![line])));
    let runner = RecordingRunner::returning(command_output(0, CLEAN_JSON, ""));
    let step = sensor_step(ScopeMode::ChangedLines);

    let findings = unwrap_scoped_findings(run_clean_sensor(&step, &ctx, &runner));

    assert!(findings.is_empty());
    let calls = runner.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].program, "clean-sensor");
    assert_eq!(
        args_of(&calls[0]),
        vec!["--json", "--only", "example.Order"]
    );
    assert_eq!(
        calls[0]
            .env
            .get(OsStr::new("SENSOR_MODE"))
            .map(std::ffi::OsString::as_os_str),
        Some(OsStr::new("strict"))
    );
}

#[test]
fn parses_error_and_warning_findings_and_handles_empty_method_name() {
    let tmp = TempDir::new().expect("tempdir");
    let line = LineRange::new(14, 14).expect("valid line");
    let ctx = setup_maven_ctx(&tmp, scope_with(ORDER_FILE, FileDiff::Tracked(vec![line])));
    let runner = RecordingRunner::returning(command_output(1, MIXED_JSON, ""));
    let step = sensor_step(ScopeMode::ChangedLines);

    let findings = unwrap_scoped_findings(run_clean_sensor(&step, &ctx, &runner));

    assert_eq!(findings.len(), 2);
    let class_finding = &findings[0];
    assert_eq!(class_finding.tool, "clean-sensor");
    assert_eq!(class_finding.rule, "threshold_compression");
    assert_eq!(class_finding.severity, Severity::Error);
    assert_eq!(class_finding.kind, FindingKind::Rule);
    assert_eq!(class_finding.location.path(), ORDER_FILE);
    assert_eq!(class_finding.location.line(), Some(1));
    assert_eq!(
        class_finding.message,
        "[smells-clean] example.Order — class exceeds complexity threshold"
    );
    assert_eq!(class_finding.end_line, None);

    let method_finding = &findings[1];
    assert_eq!(method_finding.tool, "clean-sensor");
    assert_eq!(method_finding.rule, "hidden_side_effect");
    assert_eq!(method_finding.severity, Severity::Warning);
    assert_eq!(method_finding.location.line(), Some(14));
    assert_eq!(
        method_finding.message,
        "[naming-clean] example.Order#total — mutates wallet balance"
    );
}

#[test]
fn returns_environment_error_on_exit_two_spawn_failure_malformed_json_or_wrong_schema() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = setup_maven_ctx(&tmp, scope_with(ORDER_FILE, FileDiff::WholeFile));
    let step = sensor_step(ScopeMode::WholeFile);

    let exit_two = RecordingRunner::returning(command_output(2, "", "sensor crashed"));
    let invalid_json = RecordingRunner::returning(command_output(1, "{not json", ""));
    let wrong_schema = RecordingRunner::returning(command_output(0, WRONG_SCHEMA_JSON, ""));
    let missing = RecordingRunner::failing(|| PlatformError::SpawnNotFound {
        program: "clean-sensor".to_owned(),
    });

    assert_env_error(
        run_clean_sensor(&step, &ctx, &exit_two),
        "clean-sensor",
        "sensor crashed",
    );
    assert_env_error(
        run_clean_sensor(&step, &ctx, &invalid_json),
        "clean-sensor",
        "invalid clean-sensor JSON",
    );
    assert_env_error(
        run_clean_sensor(&step, &ctx, &wrong_schema),
        "clean-sensor",
        "schema_version",
    );
    assert_env_error(
        run_clean_sensor(&step, &ctx, &missing),
        "clean-sensor",
        "clean-sensor",
    );
}
