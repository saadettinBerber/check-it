mod common;

use std::path::PathBuf;

use check_it_adapters::run_rustfmt;
use check_it_core::{Finding, FindingKind, Severity, ToolOutcome, collapse_format_findings};
use check_it_platform::PlatformError;

use common::{RecordingRunner, builtin_step, command_output, context_at};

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
    let no_diff =
        RecordingRunner::returning(command_output(1, "", "error: 'cargo-fmt' is not installed"));
    let exit_two = RecordingRunner::returning(command_output(2, "", "invalid option"));
    let missing = RecordingRunner::failing(|| PlatformError::SpawnNotFound {
        program: "cargo".to_owned(),
    });
    let clean = RecordingRunner::returning(command_output(0, "", ""));

    assert_env_error_contains(run_rustfmt(&step, &ctx, &no_diff), "not installed");
    assert_env_error_contains(run_rustfmt(&step, &ctx, &exit_two), "invalid option");
    assert_env_error_contains(run_rustfmt(&step, &ctx, &missing), "not found");
    assert_eq!(
        run_rustfmt(&step, &ctx, &clean),
        ToolOutcome::Findings(Vec::new())
    );
}

fn assert_cargo_fmt_call(runner: &RecordingRunner) {
    let recorded = runner.calls();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].program, "cargo");
    assert_eq!(recorded[0].args, vec!["fmt", "--all", "--", "--check"]);
    assert_eq!(recorded[0].cwd, Some(PathBuf::from("/repo")));
}

fn unwrap_findings(outcome: ToolOutcome) -> Vec<Finding> {
    let ToolOutcome::Findings(findings) = outcome else {
        panic!("expected findings, got {outcome:?}");
    };
    findings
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

fn assert_env_error_contains(outcome: ToolOutcome, needle: &str) {
    assert!(
        matches!(
            outcome,
            ToolOutcome::EnvironmentError { ref tool, ref message }
                if tool == "rustfmt" && message.contains(needle)
        ),
        "expected env error containing '{needle}', got {outcome:?}"
    );
}
