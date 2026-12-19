//! Pure domain rules for check-it with zero external dependencies.

pub mod config;
pub mod error;
pub mod plan;

pub use config::{
    ConfigLayer, DefaultsLayer, EffectiveConfig, EnvPatch, LayerOrigin, StepKind, StepKindFamily,
    StepLayer, StepSpec, merge_layers,
};
pub use error::CoreError;
pub use plan::{
    ExecutionPlan, FlowGroup, FlowSpec, OutputMode, PlanGroup, PlanStep, RunOptions, ScopeMode,
    build_plan,
};
