//! Layered YAML/JSON configuration loading and per-layer OS flattening.

mod discovery;
mod error;
mod schema;
mod validate;

pub use discovery::{
    LayerPaths, RepoPaths, embedded_default_layer, load_layers, resolve_layer_file,
};
pub use error::ConfigError;
pub use schema::{ConfigFormat, LayerContext, SCHEMA_VERSION, parse_layer_str};
