//! Pure domain rules for check-it with zero external dependencies.

pub mod config;
pub mod error;
pub mod finding;
pub mod plan;

pub use config::{
    ConfigLayer, DefaultsLayer, EffectiveConfig, EnvPatch, LayerOrigin, StepKind, StepKindFamily,
    StepLayer, StepSpec, merge_layers,
};
pub use error::CoreError;
pub use finding::{
    DiffScope, FileDiff, Finding, FindingKind, LineRange, Location, Severity, ShadowRule,
    apply_shadow_rules, collapse_format_findings, deduplicate_findings, filter_findings_by_scope,
};
pub use plan::{
    ExecutionPlan, FlowGroup, FlowSpec, OutputMode, PlanGroup, PlanStep, RunOptions, ScopeMode,
    build_plan,
};
