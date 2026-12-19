mod common;

use std::fs;
use std::path::PathBuf;

use check_it_adapters::AdapterContext;
use check_it_adapters::error_prone::run_error_prone;
use check_it_core::{Finding, FindingKind, PlanStep, ScopeMode, Severity};
use check_it_platform::CommandSpec;
use tempfile::TempDir;

use common::{
    RecordingRunner, args_of, assert_env_error, builtin_step, command_output, context_at,
    unwrap_scoped_findings, whole_file_scope, write_file,
};

const CORE_JAR: &str = "error_prone_core-2.52.0-with-dependencies.jar";
const DATAFLOW_JAR: &str = "dataflow-errorprone-3.41.0-eisop1.jar";

#[test]
fn groups_maven_modules_and_parses_error_and_warning_findings() {
    let tmp = TempDir::new().expect("create tempdir");
    let mut ctx = setup_java_workspace(&tmp);
    seed_ep_jars(&ctx);
    ctx.diff_scope = Some(whole_file_scope(&[
        "mod-a/src/main/java/com/example/A.java",
        "mod-b/src/main/java/com/example/B.java",
        "mod-a/src/main/java/com/example/package-info.java",
        "mod-b/src/main/java/module-info.java",
    ]));
    let runner = RecordingRunner::with_fn(respond_with_ep_diagnostics);

    let findings = unwrap_scoped_findings(run_error_prone(&ep_step(), &ctx, &runner));

    assert_ep_findings(&findings);
    assert_maven_and_javac_calls(&runner.calls());
}

#[test]
fn returns_env_error_for_missing_pom_jars_or_plain_javac_errors() {
    assert_missing_pom_error();
    assert_missing_jar_error();
    assert_plain_javac_error();
}

#[test]
fn uses_join_paths_and_reuses_existing_classpath() {
    let tmp = TempDir::new().expect("create tempdir");
    let mut ctx = setup_java_workspace(&tmp);
    seed_ep_jars(&ctx);
    let existing = std::env::join_paths([PathBuf::from("libs/a.jar"), PathBuf::from("libs/b.jar")])
        .expect("join fixture cp")
        .to_string_lossy()
        .into_owned();
    write_file(
        &ctx.workspace_root.join("target/classpath.txt"),
        &format!(" {existing} "),
    );
    ctx.diff_scope = Some(whole_file_scope(&["src/main/java/com/example/App.java"]));
    let runner = RecordingRunner::returning(command_output(0, "", ""));

    let findings = unwrap_scoped_findings(run_error_prone(&ep_step(), &ctx, &runner));

    assert!(findings.is_empty());
    let calls = runner.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].program, "javac");
    assert_jdk_flags_and_joined_paths(&calls[0], &ctx);
}

fn assert_missing_pom_error() {
    let tmp = TempDir::new().expect("create tempdir");
    let mut ctx = setup_java_workspace(&tmp);
    seed_ep_jars(&ctx);
    fs::remove_file(ctx.workspace_root.join("pom.xml")).expect("remove pom");
    ctx.diff_scope = Some(whole_file_scope(&["src/main/java/com/example/App.java"]));
    let runner = RecordingRunner::returning(command_output(0, "", ""));
    assert_env_error(
        run_error_prone(&ep_step(), &ctx, &runner),
        "error-prone",
        "pom.xml",
    );
}

fn assert_missing_jar_error() {
    let tmp = TempDir::new().expect("create tempdir");
    let mut ctx = setup_java_workspace(&tmp);
    ctx.diff_scope = Some(whole_file_scope(&["src/main/java/com/example/App.java"]));
    let runner = RecordingRunner::returning(command_output(0, "", ""));
    assert_env_error(
        run_error_prone(&ep_step(), &ctx, &runner),
        "error-prone",
        CORE_JAR,
    );
}

fn assert_plain_javac_error() {
    let tmp = TempDir::new().expect("create tempdir");
    let mut ctx = setup_java_workspace(&tmp);
    seed_ep_jars(&ctx);
    write_file(
        &ctx.workspace_root.join("target/classpath.txt"),
        "libs/a.jar",
    );
    ctx.diff_scope = Some(whole_file_scope(&["src/main/java/com/example/App.java"]));
    let stderr = "src/main/java/com/example/App.java:3: error: cannot find symbol\n";
    let runner = RecordingRunner::returning(command_output(1, "", stderr));
    assert_env_error(
        run_error_prone(&ep_step(), &ctx, &runner),
        "error-prone",
        "cannot find symbol",
    );
}

fn respond_with_ep_diagnostics(
    spec: &CommandSpec,
) -> Result<check_it_platform::CommandOutput, check_it_platform::PlatformError> {
    if spec.program == "mvn" {
        let cwd = spec.cwd.as_ref().expect("mvn cwd");
        write_file(&cwd.join("mod-a/target/classpath.txt"), "libs/a.jar");
        write_file(&cwd.join("mod-b/target/classpath.txt"), "libs/b.jar");
        return Ok(command_output(0, "", ""));
    }
    let args = args_of(spec);
    if args.iter().any(|arg| arg.contains("mod-a/")) {
        let stderr = "mod-a/src/main/java/com/example/A.java:7: error: [NullAway] deref\n";
        return Ok(command_output(1, "", stderr));
    }
    let stderr = "mod-b/src/main/java/com/example/B.java:9: warning: [UnusedVariable] unused\n";
    Ok(command_output(0, "", stderr))
}

fn assert_ep_findings(findings: &[Finding]) {
    assert_eq!(findings.len(), 2);
    assert_eq!(findings[0].tool, "error-prone");
    assert_eq!(findings[0].rule, "NullAway");
    assert_eq!(findings[0].severity, Severity::Error);
    assert_eq!(findings[0].kind, FindingKind::Rule);
    assert_eq!(
        findings[0].location.path(),
        "mod-a/src/main/java/com/example/A.java"
    );
    assert_eq!(findings[0].location.line(), Some(7));
    assert_eq!(findings[1].tool, "error-prone");
    assert_eq!(findings[1].rule, "UnusedVariable");
    assert_eq!(findings[1].severity, Severity::Warning);
    assert_eq!(findings[1].kind, FindingKind::Rule);
    assert_eq!(
        findings[1].location.path(),
        "mod-b/src/main/java/com/example/B.java"
    );
    assert_eq!(findings[1].location.line(), Some(9));
}

fn assert_maven_and_javac_calls(calls: &[CommandSpec]) {
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].program, "mvn");
    let mvn_args = args_of(&calls[0]);
    assert!(mvn_args.contains(&"-pl".to_owned()));
    assert!(mvn_args.contains(&"mod-a,mod-b".to_owned()));
    assert!(mvn_args.contains(&"process-test-classes".to_owned()));
    assert!(mvn_args.contains(&"dependency:build-classpath".to_owned()));
    assert_module_javac_call(&calls[1], "A.java", "B.java");
    assert_module_javac_call(&calls[2], "B.java", "A.java");
}

fn assert_module_javac_call(spec: &CommandSpec, expected: &str, excluded: &str) {
    assert_eq!(spec.program, "javac");
    let args = args_of(spec);
    assert!(args.iter().any(|arg| arg.ends_with(expected)), "{args:?}");
    assert!(!args.iter().any(|arg| arg.ends_with(excluded)), "{args:?}");
    assert!(
        !args.iter().any(|arg| arg.ends_with("package-info.java")),
        "{args:?}"
    );
    assert!(
        !args.iter().any(|arg| arg.ends_with("module-info.java")),
        "{args:?}"
    );
}

fn assert_jdk_flags_and_joined_paths(spec: &CommandSpec, ctx: &AdapterContext) {
    let args = args_of(spec);
    assert_jdk_flags(&args);
    assert_joined_paths(&args, ctx);
}

fn assert_jdk_flags(args: &[String]) {
    let exports = [
        "api",
        "file",
        "main",
        "model",
        "parser",
        "processing",
        "tree",
        "util",
    ];
    assert_module_access_flags(args, "exports", &exports);
    assert_module_access_flags(args, "opens", &["code", "comp"]);
    assert_compiler_flags(args);
}

fn assert_module_access_flags(args: &[String], kind: &str, pkgs: &[&str]) {
    for pkg in pkgs {
        let flag = format!("-J--add-{kind}=jdk.compiler/com.sun.tools.javac.{pkg}=ALL-UNNAMED");
        assert!(args.contains(&flag), "missing {flag}");
    }
}

fn assert_compiler_flags(args: &[String]) {
    for flag in [
        "-XDcompilePolicy=simple",
        "-XDaddTypeAnnotationsToSymbol=true",
        "--should-stop=ifError=FLOW",
        "-Xplugin:ErrorProne -XepDisableWarningsInGeneratedCode",
    ] {
        assert!(args.contains(&flag.to_owned()), "missing {flag}");
    }
}

fn assert_joined_paths(args: &[String], ctx: &AdapterContext) {
    let cp_paths = split_flag_paths(args, "-cp");
    assert!(cp_paths.contains(&PathBuf::from("libs/a.jar")));
    assert!(cp_paths.contains(&PathBuf::from("libs/b.jar")));
    let pp_paths = split_flag_paths(args, "-processorpath");
    assert!(pp_paths.contains(&ctx.data_dir.join(CORE_JAR)));
    assert!(pp_paths.contains(&ctx.data_dir.join(DATAFLOW_JAR)));
}

fn split_flag_paths(args: &[String], flag: &str) -> Vec<PathBuf> {
    let idx = args
        .iter()
        .position(|arg| arg == flag)
        .expect("flag present");
    std::env::split_paths(&args[idx + 1]).collect()
}

fn setup_java_workspace(tmp: &TempDir) -> AdapterContext {
    let root = tmp.path().join("repo");
    let temp = tmp.path().join("temp");
    write_file(&root.join("pom.xml"), "<project/>");
    context_at(root, temp)
}

fn seed_ep_jars(ctx: &AdapterContext) {
    write_file(&ctx.data_dir.join(CORE_JAR), "jar");
    write_file(&ctx.data_dir.join(DATAFLOW_JAR), "jar");
}

fn ep_step() -> PlanStep {
    PlanStep {
        step: builtin_step("error-prone"),
        scope_mode: ScopeMode::ChangedLines,
    }
}
