//! Adapter for Error Prone static analysis via `javac`.

use check_it_core::{PlanStep, ToolOutcome};
use check_it_platform::CommandRunner;

use crate::context::{AdapterContext, env_error};

/// Runs Error Prone via `javac` against changed Java source files per Maven module.
pub fn run_error_prone(
    _plan_step: &PlanStep,
    _ctx: &AdapterContext,
    _runner: &dyn CommandRunner,
) -> ToolOutcome {
    env_error("error-prone", "not implemented".to_owned())
}
