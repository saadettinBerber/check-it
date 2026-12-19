use std::num::NonZeroUsize;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FormatMode {
    #[default]
    CheckOnly,
    Apply,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOptions {
    pub flow_name: String,
    pub scope_mode: ScopeMode,
    pub output_mode: OutputMode,
    pub format_mode: FormatMode,
    pub max_body: Option<NonZeroUsize>,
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
    pub format_mode: FormatMode,
    pub max_body: Option<NonZeroUsize>,
    pub groups: Vec<PlanGroup>,
}

pub fn build_plan(
    config: &EffectiveConfig,
    options: &RunOptions,
) -> Result<ExecutionPlan, CoreError> {
    let flow = config
        .flows
        .get(&options.flow_name)
        .ok_or_else(|| CoreError::UnknownFlow {
            flow_name: options.flow_name.clone(),
        })?;
    let groups = resolve_groups(config, flow, options)?;
    Ok(ExecutionPlan {
        flow_name: options.flow_name.clone(),
        diff_scoped: flow.diff_scoped,
        output_mode: options.output_mode,
        format_mode: options.format_mode,
        max_body: options.max_body,
        groups,
    })
}

fn resolve_groups(
    config: &EffectiveConfig,
    flow: &FlowSpec,
    options: &RunOptions,
) -> Result<Vec<PlanGroup>, CoreError> {
    let mut resolved = Vec::new();
    for group in &flow.groups {
        if let Some(plan_group) = resolve_group(config, group, options)? {
            resolved.push(plan_group);
        }
    }
    Ok(resolved)
}

fn resolve_group(
    config: &EffectiveConfig,
    group: &FlowGroup,
    options: &RunOptions,
) -> Result<Option<PlanGroup>, CoreError> {
    match group {
        FlowGroup::Parallel(ids) => {
            let steps = resolve_steps(config, ids, options)?;
            Ok((!steps.is_empty()).then_some(PlanGroup::Parallel(steps)))
        }
        FlowGroup::Serial(ids) => {
            let steps = resolve_steps(config, ids, options)?;
            Ok((!steps.is_empty()).then_some(PlanGroup::Serial(steps)))
        }
    }
}

fn resolve_steps(
    config: &EffectiveConfig,
    step_ids: &[String],
    options: &RunOptions,
) -> Result<Vec<PlanStep>, CoreError> {
    let mut steps = Vec::new();
    for step_id in step_ids {
        let spec = config
            .steps
            .get(step_id)
            .ok_or_else(|| CoreError::UnknownStep {
                flow_name: options.flow_name.clone(),
                step_id: step_id.clone(),
            })?;
        if spec.enabled {
            steps.push(PlanStep {
                step: spec.clone(),
                scope_mode: options.scope_mode,
            });
        }
    }
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::num::NonZeroUsize;

    use super::{
        FlowGroup, FlowSpec, FormatMode, OutputMode, PlanGroup, RunOptions, ScopeMode, build_plan,
    };
    use crate::config::{EffectiveConfig, LayerOrigin, StepKind, StepSpec};
    use crate::error::CoreError;

    fn enabled_step(id: &str) -> StepSpec {
        build_step(id, StepState::Enabled)
    }

    fn disabled_step(id: &str) -> StepSpec {
        build_step(id, StepState::Disabled)
    }

    enum StepState {
        Enabled,
        Disabled,
    }

    fn build_step(id: &str, state: StepState) -> StepSpec {
        StepSpec {
            id: id.to_owned(),
            enabled: matches!(state, StepState::Enabled),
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

    fn parallel(ids: &[&str]) -> FlowGroup {
        FlowGroup::Parallel(ids.iter().map(|id| (*id).to_owned()).collect())
    }

    fn serial(ids: &[&str]) -> FlowGroup {
        FlowGroup::Serial(ids.iter().map(|id| (*id).to_owned()).collect())
    }

    fn scoped_flow(groups: Vec<FlowGroup>) -> FlowSpec {
        FlowSpec {
            groups,
            diff_scoped: true,
        }
    }

    fn full_flow(groups: Vec<FlowGroup>) -> FlowSpec {
        FlowSpec {
            groups,
            diff_scoped: false,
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
            shadow_rules: Vec::new(),
            strict: false,
            timeout_secs: None,
        }
    }

    fn run_options(flow_name: &str) -> RunOptions {
        RunOptions {
            flow_name: flow_name.to_owned(),
            scope_mode: ScopeMode::ChangedLines,
            output_mode: OutputMode::Default,
            format_mode: FormatMode::CheckOnly,
            max_body: None,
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
        let flow = scoped_flow(vec![parallel(&["rustfmt", "clippy"]), serial(&["mutants"])]);
        let steps = vec![
            enabled_step("rustfmt"),
            enabled_step("clippy"),
            enabled_step("mutants"),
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
        let scoped = scoped_flow(vec![serial(&["clippy"])]);
        let full = full_flow(vec![serial(&["clippy"])]);
        let config = sample_config(
            vec![enabled_step("clippy")],
            vec![("scoped", scoped), ("full", full)],
        );

        let scoped_plan = build_plan(&config, &run_options("scoped")).expect("scoped plan");
        let full_plan = build_plan(&config, &run_options("full")).expect("full plan");

        assert!(scoped_plan.diff_scoped);
        assert!(!full_plan.diff_scoped);
    }

    #[test]
    fn excludes_disabled_steps_and_rejects_unknown_step_references() {
        let filtered = scoped_flow(vec![parallel(&["off"]), serial(&["on", "off"])]);
        let broken = scoped_flow(vec![serial(&["ghost"])]);
        let config = sample_config(
            vec![enabled_step("on"), disabled_step("off")],
            vec![("filtered", filtered), ("broken", broken)],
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

    #[test]
    fn rejects_unknown_flow_name() {
        let config = sample_config(vec![enabled_step("on")], vec![]);
        assert_eq!(
            build_plan(&config, &run_options("missing")),
            Err(CoreError::UnknownFlow {
                flow_name: "missing".to_owned(),
            })
        );
    }

    #[test]
    fn propagates_format_mode_and_max_body_into_execution_plan() {
        let config = sample_config(
            vec![enabled_step("fmt")],
            vec![("check", scoped_flow(vec![serial(&["fmt"])]))],
        );
        let limit = NonZeroUsize::new(15);
        let options = RunOptions {
            flow_name: "check".to_owned(),
            scope_mode: ScopeMode::ChangedLines,
            output_mode: OutputMode::Default,
            format_mode: FormatMode::Apply,
            max_body: limit,
        };

        let plan = build_plan(&config, &options).expect("plan should build");

        assert_eq!(FormatMode::default(), FormatMode::CheckOnly);
        assert_eq!(plan.format_mode, FormatMode::Apply);
        assert_eq!(plan.max_body, limit);
    }
}
