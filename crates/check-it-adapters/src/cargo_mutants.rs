//! Adapter for `cargo-mutants` differential mutation testing.

use check_it_core::{PlanStep, ToolOutcome};
use check_it_platform::CommandRunner;

use crate::context::{AdapterContext, env_error};

/// Runs baseline workspace tests and `cargo mutants` against changed Rust files.
pub fn run_cargo_mutants(
    _plan_step: &PlanStep,
    _ctx: &AdapterContext,
    _runner: &dyn CommandRunner,
) -> ToolOutcome {
    env_error("cargo-mutants", "not implemented".to_owned())
}
