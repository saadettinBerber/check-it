mod common;

use std::fs;
use std::path::Path;

use check_it_adapters::AdapterContext;
use check_it_adapters::pit::run_pit;
use check_it_core::{DiffScope, FileDiff, Finding, FindingKind, PlanStep, ScopeMode, Severity};
use check_it_platform::CommandSpec;
use tempfile::TempDir;

use common::{
    RecordingRunner, args_of, assert_env_error, builtin_step, command_output, context_at,
    unwrap_scoped_findings,
};

const PIT_JUNIT5_JAR: &str = "pitest-junit5-plugin-1.2.3.jar";
const SAMPLE_MUTATIONS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<mutations>
  <mutation detected="false" status="SURVIVED">
    <sourceFile>Calc.java</sourceFile>
    <mutatedClass>com.example.Calc</mutatedClass>
    <lineNumber>12</lineNumber>
    <description>replaced int return with 0 &amp; &lt;tag&gt; &quot;q&quot; &apos;a&apos;</description>
  </mutation>
  <mutation detected="false" status="NO_COVERAGE">
    <sourceFile>Calc.java</sourceFile>
    <mutatedClass>com.example.Calc</mutatedClass>
    <lineNumber>18</lineNumber>
    <description>negated conditional</description>
  </mutation>
  <mutation detected="false" status="NO_COVERAGE">
    <sourceFile>Calc.java</sourceFile>
    <mutatedClass>com.example.Calc</mutatedClass>
    <lineNumber>18</lineNumber>
    <description>changed boundary</description>
  </mutation>
  <mutation detected="true" status="KILLED">
    <sourceFile>Calc.java</sourceFile>
    <mutatedClass>com.example.Calc</mutatedClass>
    <lineNumber>22</lineNumber>
    <description>removed call</description>
  </mutation>
</mutations>
"#;

#[test]
fn maps_changed_main_and_test_files_to_pit_targets_excluding_it() {
    let tmp = TempDir::new().expect("create tempdir");
    let mut ctx = setup_pit_workspace(&tmp);
    seed_target_mapping_sources(&mut ctx);
    let runner = RecordingRunner::with_fn(|spec| respond_with_report(spec, ""));

    let findings = unwrap_scoped_findings(run_pit(&pit_step(), &ctx, &runner));

    assert!(findings.is_empty());
    assert_pit_target_args(&args_of(&runner.calls()[0]));
}

#[test]
fn runs_single_maven_command_for_build_classpath_and_pit() {
    let tmp = TempDir::new().expect("create tempdir");
    let mut ctx = setup_pit_workspace(&tmp);
    write_file(
        &ctx.workspace_root.join("target/pit-reports/mutations.xml"),
        "stale",
    );
    ctx.diff_scope = Some(whole_file_scope(&["src/main/java/com/example/Calc.java"]));
    let jar_path = ctx.data_dir.join(PIT_JUNIT5_JAR);
    let runner = RecordingRunner::with_fn(assert_stale_removed_and_respond);

    let _ = unwrap_scoped_findings(run_pit(&pit_step(), &ctx, &runner));

    assert_eq!(runner.calls().len(), 1);
    assert_eq!(runner.calls()[0].program, "mvn");
    assert_pit_maven_args(&args_of(&runner.calls()[0]), &jar_path);
}

fn seed_target_mapping_sources(ctx: &mut AdapterContext) {
    write_file(
        &ctx.workspace_root
            .join("src/main/java/com/example/Calc.java"),
        "class Calc {}",
    );
    write_file(
        &ctx.workspace_root
            .join("src/main/java/com/example/Order.java"),
        "class Order {}",
    );
    ctx.diff_scope = Some(whole_file_scope(&[
        "src/main/java/com/example/Calc.java",
        "src/test/java/com/example/OrderIT.java",
        "src/test/java/com/example/GhostTest.java",
    ]));
}

fn assert_pit_target_args(args: &[String]) {
    assert_arg_eq(
        args,
        "-DtargetClasses=com.example.Calc,com.example.Calc$*,com.example.Order,com.example.Order$*",
    );
    assert_arg_eq(args, "-DtargetTests=com.example.*Test,com.example.*Tests");
    assert_arg_eq(args, "-DexcludedTestClasses=*IT");
}

fn assert_stale_removed_and_respond(
    spec: &CommandSpec,
) -> Result<check_it_platform::CommandOutput, check_it_platform::PlatformError> {
    let report = spec
        .cwd
        .as_ref()
        .expect("cwd")
        .join("target/pit-reports/mutations.xml");
    assert!(!report.exists(), "stale mutations.xml must be removed");
    respond_with_report(spec, "")
}

fn assert_pit_maven_args(args: &[String], jar_path: &Path) {
    assert!(args.contains(&"process-test-classes".to_owned()));
    assert!(args.contains(&"dependency:build-classpath".to_owned()));
    assert!(args.contains(&"org.pitest:pitest-maven:1.30.2:mutationCoverage".to_owned()));
    assert_arg_eq(
        args,
        &format!("-DadditionalClasspathElements={}", jar_path.display()),
    );
    assert_arg_eq(args, "-DoutputFormats=XML,HTML");
    assert_arg_eq(args, "-DtimestampedReports=false");
}

#[test]
fn decodes_mutations_xml_and_deduplicates_no_coverage_warnings() {
    let tmp = TempDir::new().expect("create tempdir");
    let mut ctx = setup_pit_workspace(&tmp);
    ctx.diff_scope = Some(whole_file_scope(&["src/main/java/com/example/Calc.java"]));
    let runner = RecordingRunner::with_fn(|spec| respond_with_report(spec, SAMPLE_MUTATIONS_XML));

    let findings = unwrap_scoped_findings(run_pit(&pit_step(), &ctx, &runner));

    assert_decoded_pit_findings(&findings);
}

#[test]
fn warns_on_module_without_tests_and_errors_when_report_missing() {
    assert_warns_without_tests_dir();
    assert_errors_when_tests_dir_exists_without_report();
    assert_maven_failure_writes_log();
}

fn assert_warns_without_tests_dir() {
    let tmp = TempDir::new().expect("create tempdir");
    let mut ctx = setup_pit_workspace(&tmp);
    ctx.diff_scope = Some(whole_file_scope(&[
        "mod-no-tests/src/main/java/com/example/Calc.java",
    ]));
    let runner = RecordingRunner::returning(command_output(0, "", ""));

    let findings = unwrap_scoped_findings(run_pit(&pit_step(), &ctx, &runner));

    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool, "pit");
    assert_eq!(findings[0].rule, "pit");
    assert_eq!(findings[0].severity, Severity::Warning);
}

fn assert_errors_when_tests_dir_exists_without_report() {
    let tmp = TempDir::new().expect("create tempdir");
    let mut ctx = setup_pit_workspace(&tmp);
    fs::create_dir_all(ctx.workspace_root.join("mod-with-tests/src/test/java")).expect("test dir");
    ctx.diff_scope = Some(whole_file_scope(&[
        "mod-with-tests/src/main/java/com/example/Calc.java",
    ]));
    let runner = RecordingRunner::returning(command_output(0, "", ""));

    assert_env_error(run_pit(&pit_step(), &ctx, &runner), "pit", "mutations.xml");
}

fn assert_maven_failure_writes_log() {
    let tmp = TempDir::new().expect("create tempdir");
    let mut ctx = setup_pit_workspace(&tmp);
    ctx.target_dir = Some(ctx.workspace_root.join("target"));
    fs::create_dir_all(ctx.target_dir.as_ref().expect("target")).expect("target dir");
    ctx.diff_scope = Some(whole_file_scope(&["src/main/java/com/example/Calc.java"]));
    let runner = RecordingRunner::returning(command_output(1, "mvn out", "compile boom"));

    assert_env_error(run_pit(&pit_step(), &ctx, &runner), "pit", "compile boom");
    let log = fs::read_to_string(ctx.workspace_root.join("target/check-it/java-final.log"))
        .expect("read java-final.log");
    assert!(log.contains("mvn out") && log.contains("compile boom"));
}

fn assert_decoded_pit_findings(findings: &[Finding]) {
    assert_eq!(findings.len(), 2);
    assert_eq!(findings[0].tool, "pit");
    assert_eq!(findings[0].rule, "pit");
    assert_eq!(findings[0].severity, Severity::Warning);
    assert_eq!(findings[0].kind, FindingKind::Rule);
    assert_eq!(
        findings[0].location.path(),
        "src/main/java/com/example/Calc.java"
    );
    assert_eq!(findings[0].location.line(), Some(12));
    assert!(findings[0].message.contains("Mutant survived:"));
    assert!(findings[0].message.contains("& <tag> \"q\" 'a'"));
    assert_eq!(findings[1].location.line(), Some(18));
    assert_eq!(findings[1].message, "No test runs this line");
}

fn respond_with_report(
    spec: &CommandSpec,
    xml: &str,
) -> Result<check_it_platform::CommandOutput, check_it_platform::PlatformError> {
    let report = spec
        .cwd
        .as_ref()
        .expect("cwd")
        .join("target/pit-reports/mutations.xml");
    write_file(&report, xml);
    Ok(command_output(0, "", ""))
}

fn assert_arg_eq(args: &[String], expected: &str) {
    assert!(
        args.iter().any(|arg| arg == expected),
        "expected arg '{expected}' in {args:?}"
    );
}

fn setup_pit_workspace(tmp: &TempDir) -> AdapterContext {
    let root = tmp.path().join("repo");
    let temp = tmp.path().join("temp");
    write_file(&root.join("pom.xml"), "<project/>");
    let ctx = context_at(root, temp);
    write_file(&ctx.data_dir.join(PIT_JUNIT5_JAR), "jar");
    ctx
}

fn whole_file_scope(paths: &[&str]) -> DiffScope {
    let mut scope = DiffScope::new();
    for path in paths {
        scope.insert(*path, FileDiff::WholeFile).expect("insert");
    }
    scope
}

fn pit_step() -> PlanStep {
    PlanStep {
        step: builtin_step("pit"),
        scope_mode: ScopeMode::ChangedLines,
    }
}

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, content).expect("write fixture file");
}
