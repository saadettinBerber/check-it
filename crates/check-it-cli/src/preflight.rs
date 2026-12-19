//! Preflight verification for required executables on enabled plan steps.

use check_it_core::{ExecutionPlan, LayerOrigin, PlanGroup, PlanStep, StepSpec};
use check_it_platform::find_executable;

/// Describes a missing required tool together with its step and layer provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingToolError {
    pub tool: String,
    pub step_id: String,
    pub origin: LayerOrigin,
}

impl std::fmt::Display for MissingToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "missing required tool `{}` for step `{}` (defined in layer `{}`)",
            self.tool,
            self.step_id,
            layer_label(self.origin)
        )
    }
}

/// Checks every `requires` entry across all steps scheduled in `plan`.
pub fn verify_required_tools(plan: &ExecutionPlan) -> Result<(), MissingToolError> {
    for group in &plan.groups {
        verify_group(group_steps(group))?;
    }
    Ok(())
}

/// Formats a layer provenance value as a concise human-readable label.
pub const fn layer_label(origin: LayerOrigin) -> &'static str {
    match origin {
        LayerOrigin::Embedded => "embedded",
        LayerOrigin::Global => "global",
        LayerOrigin::Project => "project",
        LayerOrigin::WorktreeGitDir => "worktree git-dir",
        LayerOrigin::WorktreeLocal => "worktree local",
    }
}

pub(crate) fn group_steps(group: &PlanGroup) -> &[PlanStep] {
    match group {
        PlanGroup::Parallel(steps) | PlanGroup::Serial(steps) => steps,
    }
}

fn verify_group(steps: &[PlanStep]) -> Result<(), MissingToolError> {
    for plan_step in steps {
        verify_step(&plan_step.step)?;
    }
    Ok(())
}

fn verify_step(step: &StepSpec) -> Result<(), MissingToolError> {
    for tool in &step.requires {
        if find_executable(tool).is_none() {
            return Err(MissingToolError {
                tool: tool.clone(),
                step_id: step.id.clone(),
                origin: step.origin,
            });
        }
    }
    Ok(())
}
