//! Layered YAML/JSON configuration loading and per-layer OS flattening.

mod error;
mod schema;

pub use error::ConfigError;
pub use schema::{ConfigFormat, LayerContext, SCHEMA_VERSION, parse_layer_str};
