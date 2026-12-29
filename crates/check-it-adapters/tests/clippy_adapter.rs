mod common;

use std::fs;
use std::path::Path;

use check_it_adapters::{item_end, run_clippy};
use check_it_core::{Finding, Severity};
use tempfile::TempDir;

use common::{
    RecordingRunner, assert_env_error, builtin_step, command_output, context_at, unwrap_findings,
};

#[test]
fn grades_too_many_lines_warn_up_to_twenty_and_error_above() {
    let tmp = TempDir::new().expect("tempdir");
    let source = "fn ok() {\n    let a = 1;\n}\nfn big() {\n    let b = 2;\n}\n";
    write_src(&tmp.path().join("src/lib.rs"), source);
    let json = concat!(
        r#"{"reason":"compiler-message","target":{"kind":["lib"]},"message":{"level":"warning","message":"this function has too many lines (20/4)","code":{"code":"clippy::too_many_lines"},"spans":[{"file_name":"src/lib.rs","line_start":1,"is_primary":true}]}}"#,
        "\n",
        r#"{"reason":"compiler-message","target":{"kind":["lib"]},"message":{"level":"warning","message":"this function has too many lines (21/4)","code":{"code":"clippy::too_many_lines"},"spans":[{"file_name":"src/lib.rs","line_start":4,"is_primary":true}]}}"#,
        "\n",
    );
    let runner = RecordingRunner::returning(command_output(0, json, ""));
    let ctx = context_at(tmp.path().to_path_buf(), tmp.path().join("tmp"));

    let findings = unwrap_findings(run_clippy(&builtin_step("clippy"), &ctx, &runner));

    assert_clippy_invocation(&runner);
    assert_eq!(findings.len(), 2);
    assert_eq!(findings[0].severity, Severity::Warning);
    assert_eq!(findings[0].end_line, Some(3));
    assert_eq!(findings[1].severity, Severity::Error);
    assert_eq!(findings[1].end_line, Some(6));
}

#[test]
fn skips_test_only_lints_for_test_and_bench_targets() {
    let tmp = TempDir::new().expect("tempdir");
    let json = [
        diag_json("test", "clippy::unwrap_used", ("src/a.rs", 1)),
        diag_json("bench", "clippy::dbg_macro", ("src/a.rs", 2)),
        diag_json("test", "clippy::wildcard_imports", ("src/a.rs", 3)),
        diag_json("test", "clippy::too_many_arguments", ("src/a.rs", 4)),
        diag_json("lib", "clippy::unwrap_used", ("src/a.rs", 5)),
        diag_json("lib", "clippy::wildcard_imports", ("src/a.rs", 6)),
        diag_json(
            "lib",
            "clippy::allow_attributes_without_reason",
            ("src/a.rs", 7),
        ),
    ]
    .join("\n");
    let runner = RecordingRunner::returning(command_output(0, &json, ""));
    let ctx = context_at(tmp.path().to_path_buf(), tmp.path().join("tmp"));

    let findings = unwrap_findings(run_clippy(&builtin_step("clippy"), &ctx, &runner));
    assert_eq!(
        summarize_findings(&findings),
        vec![
            ("too_many_arguments", Some(4), Severity::Error),
            ("unwrap_used", Some(5), Severity::Error),
            ("wildcard_imports", Some(6), Severity::Error),
            ("allow_attributes_without_reason", Some(7), Severity::Error),
        ]
    );
}

#[test]
fn item_end_ignores_braces_inside_strings_and_comments() {
    let source = concat!(
        "fn tricky() {\n",
        "    let s = \"}}} fake close\";\n",
        "    let r = r#\"}}}\"#;\n",
        "    let c = '}';\n",
        "    let q = '\\'';\n",
        "    // }\n",
        "    /* nested /* } */ } */\n",
        "}\n",
        "fn after() {}\n",
    );

    assert_eq!(item_end(source, 1), 8);
    assert_eq!(item_end(source, 9), 9);
}

#[test]
fn compiler_error_code_returns_environment_error() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = context_at(tmp.path().to_path_buf(), tmp.path().join("tmp"));
    let step = builtin_step("clippy");
    let coded = r#"{"reason":"compiler-message","target":{"kind":["lib"]},"message":{"level":"error","message":"mismatched types","code":{"code":"E0308"},"spans":[{"file_name":"src/lib.rs","line_start":1,"is_primary":true}]}}"#;
    let missing = r#"{"reason":"compiler-message","target":{"kind":["lib"]},"message":{"level":"error","message":"could not compile","code":null,"spans":[]}}"#;
    let r_coded = RecordingRunner::returning(command_output(101, coded, ""));
    let r_missing = RecordingRunner::returning(command_output(101, missing, ""));

    assert_env_error(run_clippy(&step, &ctx, &r_coded), "clippy", "E0308");
    assert_env_error(
        run_clippy(&step, &ctx, &r_missing),
        "clippy",
        "could not compile",
    );
}

fn diag_json(kind: &str, code: &str, span: (&str, usize)) -> String {
    let (file, line) = span;
    format!(
        r#"{{"reason":"compiler-message","target":{{"kind":["{kind}"]}},"message":{{"level":"warning","message":"{code} hit","code":{{"code":"{code}"}},"spans":[{{"file_name":"{file}","line_start":{line},"is_primary":true}}]}}}}"#
    )
}

fn write_src(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create src dir");
    }
    fs::write(path, content).expect("write src");
}

fn summarize_findings(findings: &[Finding]) -> Vec<(&str, Option<usize>, Severity)> {
    findings
        .iter()
        .map(|f| (f.rule.as_str(), f.location.line(), f.severity))
        .collect()
}

fn assert_clippy_invocation(runner: &RecordingRunner) {
    let calls = runner.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].program, "cargo");
    assert!(
        calls[0]
            .env
            .contains_key(std::ffi::OsStr::new("CLIPPY_CONF_DIR"))
    );
    assert!(calls[0].args.iter().any(|a| a == "--message-format=json"));
    assert!(calls[0].args.iter().any(|a| a == "clippy::too_many_lines"));
}
