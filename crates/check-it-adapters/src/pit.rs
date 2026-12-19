//! Adapter for PITest mutation coverage via Maven.

use check_it_core::{PlanStep, ToolOutcome};
use check_it_platform::CommandRunner;

use crate::context::{AdapterContext, env_error};

/// Runs PITest mutation coverage via Maven against changed Java classes and tests.
pub fn run_pit(
    _plan_step: &PlanStep,
    _ctx: &AdapterContext,
    _runner: &dyn CommandRunner,
) -> ToolOutcome {
    env_error("pit", "not implemented".to_owned())
}
