//! Pure domain rules for check-it with zero external dependencies.

pub mod config;
pub mod error;

pub use config::{
    ConfigLayer, DefaultsLayer, EffectiveConfig, EnvPatch, LayerOrigin, StepKind, StepKindFamily,
    StepLayer, StepSpec, merge_layers,
};
pub use error::CoreError;
