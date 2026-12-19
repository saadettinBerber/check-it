use std::path::PathBuf;

use check_it_core::LayerOrigin;
use thiserror::Error;

/// Errors returned while discovering, parsing, or validating configuration layers.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to parse {format} configuration for {origin:?}: {message}")]
    Parse {
        format: &'static str,
        origin: LayerOrigin,
        message: String,
    },

    #[error("unsupported schema_version {found}; expected {expected}")]
    UnsupportedSchemaVersion { found: u32, expected: u32 },

    #[error("invalid {field} '{value}': {reason}")]
    InvalidValue {
        field: String,
        value: String,
        reason: String,
    },

    #[error("invalid step '{step_id}': {reason}")]
    InvalidStep { step_id: String, reason: String },

    #[error("invalid flow '{flow_name}': {reason}")]
    InvalidFlow { flow_name: String, reason: String },

    #[error("conflicting configuration files in {layer:?} layer: {files:?}")]
    ConflictingLayerFiles {
        layer: LayerOrigin,
        files: Vec<PathBuf>,
    },

    #[error("failed to read configuration file '{path}': {source}")]
    ReadFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}
