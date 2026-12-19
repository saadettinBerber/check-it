//! Layered YAML/JSON configuration loading and per-layer OS flattening.

mod discovery;
mod error;
mod schema;
mod validate;

pub use discovery::resolve_layer_file;
pub use error::ConfigError;
pub use schema::{ConfigFormat, LayerContext, SCHEMA_VERSION, parse_layer_str};
