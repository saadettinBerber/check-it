mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use check_it_adapters::{execute_plan, run_custom_step};
use check_it_core::{
    ExecutionPlan, FindingKind, LayerOrigin, OutputMode, PlanGroup, PlanStep, ScopeMode, Severity,
    StepKind, StepSpec, ToolOutcome,
};
use check_it_platform::{CommandSpec, PlatformError};

use common::{RecordingRunner, command_output, context_at};

#[test]
fn custom_step_maps_exit_zero_to_clean_one_to_finding_and_two_plus_to_env_error() {
    let ctx = context_at(PathBuf::from("/repo"), PathBuf::from("/tmp"));
    let step = custom_argv_step("policy", &["check-policy", "--fast"], "crates/app");
    let clean = RecordingRunner::returning(command_output(0, "", ""));
    let fail_one = RecordingRunner::returning(command_output(1, "", "rule violated"));

    assert_eq!(
        run_custom_step(&step, &ctx, &clean),
        ToolOutcome::Findings(Vec::new())
    );
    assert_single_custom_finding(run_custom_step(&step, &ctx, &fail_one));
    assert_custom_call_env_and_cwd(&fail_one);
    assert_custom_env_errors(&step, &ctx);
}

#[test]
fn parallel_execution_returns_outcomes_in_plan_order_regardless_of_completion() {
    let ctx = context_at(PathBuf::from("/repo"), PathBuf::from("/tmp"));
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let gate_clone = Arc::clone(&gate);
    let runner = RecordingRunner::with_fn(move |spec| run_gated_step(spec, &gate_clone));
    let plan = parallel_plan(&["first", "second"]);

    let outcomes = execute_plan(&plan, &ctx, &runner);

    let messages: Vec<&str> = outcomes.iter().map(extract_finding_message).collect();
    assert_eq!(messages, vec!["first-msg", "second-msg"]);
}

#[test]
fn worker_panic_is_converted_to_environment_error() {
    let ctx = context_at(PathBuf::from("/repo"), PathBuf::from("/tmp"));
    let runner = RecordingRunner::with_fn(|spec| {
        if spec.program == "boom" {
            panic!("simulated worker crash");
        }
        Ok(command_output(1, "still ran", ""))
    });
    let plan = parallel_plan(&["boom", "healthy"]);

    let outcomes = execute_plan(&plan, &ctx, &runner);

    assert_eq!(outcomes.len(), 2);
    assert_env_error(outcomes[0].clone(), "boom", "simulated worker crash");
    assert_eq!(extract_finding_message(&outcomes[1]), "still ran");
}

fn custom_argv_step(id: &str, argv: &[&str], working_dir: &str) -> StepSpec {
    StepSpec {
        id: id.to_owned(),
        enabled: true,
        kind: StepKind::Argv(argv.iter().map(|part| (*part).to_owned()).collect()),
        args: Vec::new(),
        requires: Vec::new(),
        env: BTreeMap::from([("MODE".to_owned(), "ci".to_owned())]),
        working_dir: Some(working_dir.to_owned()),
        timeout_secs: None,
        origin: LayerOrigin::Project,
    }
}

fn parallel_plan(names: &[&str]) -> ExecutionPlan {
    let steps = names
        .iter()
        .map(|name| PlanStep {
            step: custom_argv_step(name, &[name], "."),
            scope_mode: ScopeMode::ChangedLines,
        })
        .collect();
    ExecutionPlan {
        flow_name: "default".to_owned(),
        diff_scoped: true,
        output_mode: OutputMode::Default,
        groups: vec![PlanGroup::Parallel(steps)],
    }
}

fn run_gated_step(
    spec: &CommandSpec,
    gate: &(Mutex<bool>, Condvar),
) -> Result<check_it_platform::CommandOutput, PlatformError> {
    let (lock, cvar) = gate;
    if spec.program == "first" {
        let guard = lock.lock().unwrap_or_else(|poison| poison.into_inner());
        let (done, _) = cvar
            .wait_timeout_while(guard, Duration::from_secs(2), |ready| !*ready)
            .expect("condvar wait");
        assert!(*done, "second step did not complete before first timed out");
        return Ok(command_output(1, "first-msg", ""));
    }
    let mut guard = lock.lock().unwrap_or_else(|poison| poison.into_inner());
    *guard = true;
    cvar.notify_all();
    Ok(command_output(1, "second-msg", ""))
}

fn assert_single_custom_finding(outcome: ToolOutcome) {
    let ToolOutcome::Findings(findings) = outcome else {
        panic!("expected single finding, got {outcome:?}");
    };
    assert_eq!(findings.len(), 1);
    let finding = &findings[0];
    assert_eq!(finding.tool, "policy");
    assert_eq!(finding.rule, "policy");
    assert_eq!(finding.severity, Severity::Error);
    assert_eq!(finding.kind, FindingKind::Rule);
    assert_eq!(finding.location.path(), "crates/app");
    assert_eq!(finding.message, "rule violated");
}

fn assert_custom_call_env_and_cwd(runner: &RecordingRunner) {
    let calls = runner.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].cwd, Some(PathBuf::from("/repo/crates/app")));
    assert_eq!(
        calls[0].env.get(std::ffi::OsStr::new("MODE")),
        Some(&std::ffi::OsString::from("ci"))
    );
}

fn assert_custom_env_errors(step: &StepSpec, ctx: &check_it_adapters::AdapterContext) {
    let two_runner = RecordingRunner::returning(command_output(2, "", "bad flag"));
    let signal_runner = RecordingRunner::failing(|| PlatformError::TerminatedBySignal {
        program: "check-policy".to_owned(),
    });
    assert_env_error(
        run_custom_step(step, ctx, &two_runner),
        "policy",
        "bad flag",
    );
    assert_env_error(
        run_custom_step(step, ctx, &signal_runner),
        "policy",
        "signal",
    );
}

fn assert_env_error(outcome: ToolOutcome, expected_tool: &str, needle: &str) {
    assert!(
        matches!(
            outcome,
            ToolOutcome::EnvironmentError { ref tool, ref message }
                if tool == expected_tool && message.contains(needle)
        ),
        "expected env error for '{expected_tool}' containing '{needle}', got {outcome:?}"
    );
}

fn extract_finding_message(outcome: &ToolOutcome) -> &str {
    match outcome {
        ToolOutcome::Findings(items) => items
            .first()
            .map(|f| f.message.as_str())
            .expect("expected finding"),
        ToolOutcome::EnvironmentError { message, .. } => panic!("unexpected env error: {message}"),
    }
}
