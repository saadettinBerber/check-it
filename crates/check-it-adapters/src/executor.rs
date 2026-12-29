//! Plan executor supporting serial and `std::thread::scope` parallel groups.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};

use check_it_core::{ExecutionPlan, FormatMode, PlanGroup, PlanStep, StepKind, ToolOutcome};
use check_it_platform::CommandRunner;

use crate::cargo_mutants::run_cargo_mutants;
use crate::checkstyle::run_checkstyle;
use crate::clean_sensor::run_clean_sensor;
use crate::clippy::run_clippy;
use crate::context::{AdapterContext, env_error};
use crate::custom::run_custom_step;
use crate::error_prone::run_error_prone;
use crate::java_format::run_java_format;
use crate::law_of_demeter::run_law_of_demeter;
use crate::pit::run_pit;
use crate::rustfmt::run_rustfmt;

/// Executes every group in `plan`, returning outcomes strictly in plan order.
pub fn execute_plan(
    plan: &ExecutionPlan,
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> Vec<ToolOutcome> {
    let mut outcomes = Vec::new();
    for group in &plan.groups {
        match group {
            PlanGroup::Serial(steps) => outcomes.extend(run_serial(steps, ctx, runner)),
            PlanGroup::Parallel(steps) => outcomes.extend(run_parallel(steps, ctx, runner)),
        }
    }
    outcomes
}

/// Runs only builtin format steps sequentially in plan order with `FormatMode::Apply`.
pub fn run_format_pass(
    plan: &ExecutionPlan,
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> Vec<ToolOutcome> {
    let mut apply_ctx = ctx.clone();
    apply_ctx.format_mode = FormatMode::Apply;
    plan.groups
        .iter()
        .flat_map(group_steps)
        .filter(|plan_step| is_format_builtin(&plan_step.step.kind))
        .map(|plan_step| execute_step_guarded(plan_step, &apply_ctx, runner))
        .collect()
}

fn group_steps(group: &PlanGroup) -> &[PlanStep] {
    match group {
        PlanGroup::Serial(steps) | PlanGroup::Parallel(steps) => steps,
    }
}

fn is_format_builtin(kind: &StepKind) -> bool {
    matches!(
        kind,
        StepKind::Builtin { tool } if matches!(tool.as_str(), "rustfmt" | "google-java-format")
    )
}

fn run_serial(
    steps: &[PlanStep],
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> Vec<ToolOutcome> {
    let mut outcomes = Vec::with_capacity(steps.len());
    for plan_step in steps {
        let outcome = execute_step_guarded(plan_step, ctx, runner);
        let failed = matches!(outcome, ToolOutcome::EnvironmentError { .. });
        outcomes.push(outcome);
        if failed {
            break;
        }
    }
    outcomes
}

fn run_parallel(
    steps: &[PlanStep],
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> Vec<ToolOutcome> {
    std::thread::scope(|scope| {
        let handles: Vec<_> = steps
            .iter()
            .map(|plan_step| scope.spawn(move || execute_step_guarded(plan_step, ctx, runner)))
            .collect();
        handles
            .into_iter()
            .zip(steps)
            .map(|(handle, plan_step)| join_worker(handle, &plan_step.step.id))
            .collect()
    })
}

fn join_worker(
    handle: std::thread::ScopedJoinHandle<'_, ToolOutcome>,
    step_id: &str,
) -> ToolOutcome {
    handle
        .join()
        .unwrap_or_else(|payload| panic_outcome(step_id, payload))
}

fn execute_step_guarded(
    plan_step: &PlanStep,
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> ToolOutcome {
    let step_id = plan_step.step.id.as_str();
    match catch_unwind(AssertUnwindSafe(|| execute_step(plan_step, ctx, runner))) {
        Ok(outcome) => outcome,
        Err(payload) => panic_outcome(step_id, payload),
    }
}

fn execute_step(
    plan_step: &PlanStep,
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> ToolOutcome {
    let step = &plan_step.step;
    match &step.kind {
        StepKind::Builtin { tool } => match tool.as_str() {
            "rustfmt" => run_rustfmt(step, ctx, runner),
            "clippy" => run_clippy(step, ctx, runner),
            "google-java-format" => run_java_format(plan_step, ctx, runner),
            "checkstyle" => run_checkstyle(plan_step, ctx, runner),
            "clean-sensor" => run_clean_sensor(plan_step, ctx, runner),
            "law-of-demeter" => run_law_of_demeter(plan_step, ctx, runner),
            "cargo-mutants" => run_cargo_mutants(plan_step, ctx, runner),
            "error-prone" => run_error_prone(plan_step, ctx, runner),
            "pit" => run_pit(plan_step, ctx, runner),
            other => env_error(&step.id, format!("unsupported builtin tool: {other}")),
        },
        StepKind::Argv(_) | StepKind::Shell(_) => run_custom_step(step, ctx, runner),
    }
}

fn panic_outcome(step_id: &str, payload: Box<dyn Any + Send>) -> ToolOutcome {
    env_error(
        step_id,
        format!("worker panicked: {}", format_panic_payload(payload)),
    )
}

fn format_panic_payload(payload: Box<dyn Any + Send>) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        return (*text).to_owned();
    }
    if let Some(text) = payload.downcast_ref::<String>() {
        return text.clone();
    }
    "unknown panic payload".to_owned()
}
