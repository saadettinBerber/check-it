use crate::config::{EffectiveConfig, StepSpec};
use crate::error::CoreError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlowGroup {
    Parallel(Vec<String>),
    Serial(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowSpec {
    pub groups: Vec<FlowGroup>,
    pub diff_scoped: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeMode {
    ChangedLines,
    WholeFile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputMode {
    Default,
    Strict,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOptions {
    pub flow_name: String,
    pub scope_mode: ScopeMode,
    pub output_mode: OutputMode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanStep {
    pub step: StepSpec,
    pub scope_mode: ScopeMode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanGroup {
    Parallel(Vec<PlanStep>),
    Serial(Vec<PlanStep>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionPlan {
    pub flow_name: String,
    pub diff_scoped: bool,
    pub output_mode: OutputMode,
    pub groups: Vec<PlanGroup>,
}

pub fn build_plan(
    _config: &EffectiveConfig,
    options: &RunOptions,
) -> Result<ExecutionPlan, CoreError> {
    Ok(ExecutionPlan {
        flow_name: options.flow_name.clone(),
        diff_scoped: false,
        output_mode: options.output_mode,
        groups: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{FlowGroup, FlowSpec, OutputMode, PlanGroup, RunOptions, ScopeMode, build_plan};
    use crate::config::{EffectiveConfig, LayerOrigin, StepKind, StepSpec};
    use crate::error::CoreError;

    fn sample_step(id: &str, enabled: bool) -> StepSpec {
        StepSpec {
            id: id.to_owned(),
            enabled,
            kind: StepKind::Builtin {
                tool: id.to_owned(),
            },
            args: Vec::new(),
            requires: Vec::new(),
            env: BTreeMap::new(),
            working_dir: None,
            timeout_secs: None,
            origin: LayerOrigin::Embedded,
        }
    }

    fn sample_config(steps: Vec<StepSpec>, flows: Vec<(&str, FlowSpec)>) -> EffectiveConfig {
        EffectiveConfig {
            steps: steps
                .into_iter()
                .map(|step| (step.id.clone(), step))
                .collect(),
            flows: flows
                .into_iter()
                .map(|(name, spec)| (name.to_owned(), spec))
                .collect(),
            strict: false,
            timeout_secs: None,
        }
    }

    fn run_options(flow_name: &str) -> RunOptions {
        RunOptions {
            flow_name: flow_name.to_owned(),
            scope_mode: ScopeMode::ChangedLines,
            output_mode: OutputMode::Default,
        }
    }

    fn group_step_ids(group: &PlanGroup) -> (&str, Vec<&str>) {
        match group {
            PlanGroup::Parallel(steps) => (
                "parallel",
                steps.iter().map(|s| s.step.id.as_str()).collect(),
            ),
            PlanGroup::Serial(steps) => {
                ("serial", steps.iter().map(|s| s.step.id.as_str()).collect())
            }
        }
    }

    #[test]
    fn builds_execution_plan_preserving_parallel_and_serial_groups() {
        let flow = FlowSpec {
            groups: vec![
                FlowGroup::Parallel(vec!["rustfmt".to_owned(), "clippy".to_owned()]),
                FlowGroup::Serial(vec!["mutants".to_owned()]),
            ],
            diff_scoped: true,
        };
        let steps = vec![
            sample_step("rustfmt", true),
            sample_step("clippy", true),
            sample_step("mutants", true),
        ];
        let config = sample_config(steps, vec![("default", flow)]);

        let plan = build_plan(&config, &run_options("default")).expect("plan should build");
        let summary: Vec<_> = plan.groups.iter().map(group_step_ids).collect();

        assert_eq!(plan.flow_name, "default");
        assert_eq!(
            summary,
            vec![
                ("parallel", vec!["rustfmt", "clippy"]),
                ("serial", vec!["mutants"]),
            ]
        );
    }

    #[test]
    fn marks_plan_diff_scoped_according_to_flow_definition() {
        let scoped = FlowSpec {
            groups: vec![FlowGroup::Serial(vec!["clippy".to_owned()])],
            diff_scoped: true,
        };
        let full = FlowSpec {
            groups: vec![FlowGroup::Serial(vec!["clippy".to_owned()])],
            diff_scoped: false,
        };
        let config = sample_config(
            vec![sample_step("clippy", true)],
            vec![("scoped", scoped), ("full", full)],
        );

        let scoped_plan = build_plan(&config, &run_options("scoped")).expect("scoped plan");
        let full_plan = build_plan(&config, &run_options("full")).expect("full plan");

        assert!(scoped_plan.diff_scoped);
        assert!(!full_plan.diff_scoped);
    }

    #[test]
    fn excludes_disabled_steps_and_rejects_unknown_step_references() {
        let flow_disabled = FlowSpec {
            groups: vec![
                FlowGroup::Parallel(vec!["off".to_owned()]),
                FlowGroup::Serial(vec!["on".to_owned(), "off".to_owned()]),
            ],
            diff_scoped: true,
        };
        let flow_missing = FlowSpec {
            groups: vec![FlowGroup::Serial(vec!["ghost".to_owned()])],
            diff_scoped: true,
        };
        let config = sample_config(
            vec![sample_step("on", true), sample_step("off", false)],
            vec![("filtered", flow_disabled), ("broken", flow_missing)],
        );
        let plan = build_plan(&config, &run_options("filtered")).expect("filtered plan");
        let summary: Vec<_> = plan.groups.iter().map(group_step_ids).collect();
        let err = build_plan(&config, &run_options("broken"));
        assert_eq!(summary, vec![("serial", vec!["on"])]);
        assert_eq!(
            err,
            Err(CoreError::UnknownStep {
                flow_name: "broken".to_owned(),
                step_id: "ghost".to_owned(),
            })
        );
    }
}
