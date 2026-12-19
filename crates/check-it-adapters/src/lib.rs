//! External tool adapters and parallel execution for check-it.

mod clippy_config;
mod context;
mod rustfmt;

pub use clippy_config::{EMBEDDED_CLIPPY_TOML, resolve_clippy_conf_dir, write_merged_clippy_toml};
pub use context::{AdapterContext, AdapterError};
pub use rustfmt::{parse_rustfmt_output, run_rustfmt};
