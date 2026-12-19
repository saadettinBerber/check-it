mod common;

use std::path::PathBuf;

use check_it_adapters::run_rustfmt;
use check_it_core::{FindingKind, Severity, ToolOutcome, collapse_format_findings};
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
    let step = builtin_step("rustfmt");

    let outcome = run_rustfmt(&step, &ctx, &runner);

    let recorded = runner.calls();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].program, "cargo");
    assert_eq!(recorded[0].args, vec!["fmt", "--all", "--", "--check"]);
    assert_eq!(recorded[0].cwd, Some(PathBuf::from("/repo")));

    let ToolOutcome::Findings(findings) = outcome else {
        panic!("expected findings, got {outcome:?}");
    };
    assert_eq!(findings.len(), 3);
    assert!(findings.iter().all(|f| {
        f.tool == "rustfmt"
            && f.rule == "rustfmt"
            && f.severity == Severity::Error
            && f.kind == FindingKind::Format
    }));

    let collapsed = collapse_format_findings(&findings);
    assert_eq!(collapsed.len(), 2);
    assert_eq!(collapsed[0].location.path(), "src/lib.rs");
    assert_eq!(collapsed[0].location.line(), Some(4));
    assert!(collapsed[0].message.contains("4, 12"));
    assert_eq!(collapsed[1].location.path(), "src/main.rs");
    assert_eq!(collapsed[1].location.line(), Some(8));
}

#[test]
fn returns_environment_error_when_rustfmt_fails_without_diff() {
    let ctx = context_at(PathBuf::from("/repo"), PathBuf::from("/tmp"));
    let step = builtin_step("rustfmt");

    let exit_one_no_diff = RecordingRunner::returning(command_output(
        1,
        "",
        "error: 'cargo-fmt' is not installed",
    ));
    let exit_two = RecordingRunner::returning(command_output(2, "", "invalid option"));
    let spawn_err = RecordingRunner::failing(|| PlatformError::SpawnNotFound {
        program: "cargo".to_owned(),
    });
    let clean = RecordingRunner::returning(command_output(0, "", ""));

    assert!(matches!(
        run_rustfmt(&step, &ctx, &exit_one_no_diff),
        ToolOutcome::EnvironmentError { ref tool, ref message }
            if tool == "rustfmt" && message.contains("not installed")
    ));
    assert!(matches!(
        run_rustfmt(&step, &ctx, &exit_two),
        ToolOutcome::EnvironmentError { ref tool, .. } if tool == "rustfmt"
    ));
    assert!(matches!(
        run_rustfmt(&step, &ctx, &spawn_err),
        ToolOutcome::EnvironmentError { ref tool, ref message }
            if tool == "rustfmt" && message.contains("not found")
    ));
    assert_eq!(
        run_rustfmt(&step, &ctx, &clean),
        ToolOutcome::Findings(Vec::new())
    );
}
