//! Plan executor supporting serial and `std::thread::scope` parallel groups.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};

use check_it_core::{ExecutionPlan, PlanGroup, PlanStep, StepKind, ToolOutcome};
use check_it_platform::CommandRunner;

use crate::clippy::run_clippy;
use crate::context::AdapterContext;
use crate::custom::run_custom_step;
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

fn run_serial(
    steps: &[PlanStep],
    ctx: &AdapterContext,
    runner: &dyn CommandRunner,
) -> Vec<ToolOutcome> {
    steps
        .iter()
        .map(|plan_step| execute_step_guarded(plan_step, ctx, runner))
        .collect()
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
            .enumerate()
            .map(|(idx, handle)| join_worker(handle, &steps[idx].step.id))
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
        StepKind::Builtin { tool } if tool == "rustfmt" => run_rustfmt(step, ctx, runner),
        StepKind::Builtin { tool } if tool == "clippy" => run_clippy(step, ctx, runner),
        StepKind::Builtin { tool } => ToolOutcome::EnvironmentError {
            tool: step.id.clone(),
            message: format!("unsupported builtin tool: {tool}"),
        },
        StepKind::Argv(_) | StepKind::Shell(_) => run_custom_step(step, ctx, runner),
    }
}

fn panic_outcome(step_id: &str, payload: Box<dyn Any + Send>) -> ToolOutcome {
    ToolOutcome::EnvironmentError {
        tool: step_id.to_owned(),
        message: format!("worker panicked: {}", format_panic_payload(payload)),
    }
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
