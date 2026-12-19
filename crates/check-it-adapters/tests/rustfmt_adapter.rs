mod common;

use std::path::PathBuf;

use check_it_adapters::run_rustfmt;
use check_it_core::{
    Finding, FindingKind, FormatMode, Severity, ToolOutcome, collapse_format_findings,
};
use check_it_platform::PlatformError;

use common::{
    RecordingRunner, assert_env_error, builtin_step, command_output, context_at, unwrap_findings,
};

const SAMPLE_DIFF: &str = "\
Diff in /repo/src/lib.rs:12:
 fn  foo() {}
Diff in /repo/src/lib.rs:4:
 let  x = 1;
Diff in /repo/src/main.rs:8:
 println!(\"hi\");
";

#[test]
fn parses_rustfmt_diff_lines_and_collapses_per_file() {
    let ctx = context_at(PathBuf::from("/repo"), PathBuf::from("/tmp"));
    let runner = RecordingRunner::returning(command_output(1, SAMPLE_DIFF, ""));

    let outcome = run_rustfmt(&builtin_step("rustfmt"), &ctx, &runner);

    assert_cargo_fmt_call(&runner);
    let findings = unwrap_findings(outcome);
    assert_eq!(findings.len(), 3);
    assert!(findings.iter().all(is_rustfmt_format_error));
    assert_collapsed_pair(&collapse_format_findings(&findings));
}

#[test]
fn returns_environment_error_when_rustfmt_fails_without_diff() {
    let ctx = context_at(PathBuf::from("/repo"), PathBuf::from("/tmp"));
    let step = builtin_step("rustfmt");
    let no_diff = RecordingRunner::returning(command_output(1, "", "'cargo-fmt' not installed"));
    let exit_two = RecordingRunner::returning(command_output(2, "", "invalid option"));
    let missing = RecordingRunner::failing(|| PlatformError::SpawnNotFound {
        program: "cargo".to_owned(),
    });

    assert_env_error(
        run_rustfmt(&step, &ctx, &no_diff),
        "rustfmt",
        "not installed",
    );
    assert_env_error(
        run_rustfmt(&step, &ctx, &exit_two),
        "rustfmt",
        "invalid option",
    );
    assert_env_error(run_rustfmt(&step, &ctx, &missing), "rustfmt", "not found");
}

#[test]
fn returns_empty_findings_when_rustfmt_exits_zero() {
    let ctx = context_at(PathBuf::from("/repo"), PathBuf::from("/tmp"));
    let clean = RecordingRunner::returning(command_output(0, "", ""));

    assert_eq!(
        run_rustfmt(&builtin_step("rustfmt"), &ctx, &clean),
        ToolOutcome::Findings(Vec::new())
    );
}

#[test]
fn applies_cargo_fmt_when_format_mode_is_apply() {
    let mut ctx = context_at(PathBuf::from("/repo"), PathBuf::from("/tmp"));
    ctx.format_mode = FormatMode::Apply;
    let runner = RecordingRunner::returning(command_output(0, "", ""));
    let mut custom_step = builtin_step("rustfmt");
    custom_step.args = vec![
        "fmt".to_owned(),
        "--all".to_owned(),
        "--".to_owned(),
        "--check".to_owned(),
    ];

    let default_outcome = run_rustfmt(&builtin_step("rustfmt"), &ctx, &runner);
    let custom_outcome = run_rustfmt(&custom_step, &ctx, &runner);

    assert_eq!(default_outcome, ToolOutcome::Findings(Vec::new()));
    assert_eq!(custom_outcome, ToolOutcome::Findings(Vec::new()));
    let calls = runner.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].program, "cargo");
    assert_eq!(calls[0].args, vec!["fmt", "--all"]);
    assert_eq!(calls[0].cwd, Some(PathBuf::from("/repo")));
    assert_eq!(calls[1].args, vec!["fmt", "--all"]);
}

#[test]
fn returns_environment_error_when_cargo_fmt_apply_fails() {
    let mut ctx = context_at(PathBuf::from("/repo"), PathBuf::from("/tmp"));
    ctx.format_mode = FormatMode::Apply;
    let step = builtin_step("rustfmt");
    let nonzero = RecordingRunner::returning(command_output(1, "", "permission denied"));
    let diff_exit = RecordingRunner::returning(command_output(1, SAMPLE_DIFF, ""));
    let missing = RecordingRunner::failing(|| PlatformError::SpawnNotFound {
        program: "cargo".to_owned(),
    });

    assert_env_error(
        run_rustfmt(&step, &ctx, &nonzero),
        "rustfmt",
        "permission denied",
    );
    assert_env_error(run_rustfmt(&step, &ctx, &diff_exit), "rustfmt", "Diff in");
    assert_env_error(run_rustfmt(&step, &ctx, &missing), "rustfmt", "not found");
}

fn assert_cargo_fmt_call(runner: &RecordingRunner) {
    let recorded = runner.calls();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].program, "cargo");
    assert_eq!(recorded[0].args, vec!["fmt", "--all", "--", "--check"]);
    assert_eq!(recorded[0].cwd, Some(PathBuf::from("/repo")));
}

fn is_rustfmt_format_error(finding: &Finding) -> bool {
    finding.tool == "rustfmt"
        && finding.rule == "rustfmt"
        && finding.severity == Severity::Error
        && finding.kind == FindingKind::Format
}

fn assert_collapsed_pair(collapsed: &[Finding]) {
    assert_eq!(collapsed.len(), 2);
    assert_eq!(collapsed[0].location.path(), "src/lib.rs");
    assert_eq!(collapsed[0].location.line(), Some(4));
    assert!(collapsed[0].message.contains("4, 12"));
    assert_eq!(collapsed[1].location.path(), "src/main.rs");
    assert_eq!(collapsed[1].location.line(), Some(8));
}
