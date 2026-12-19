//! External tool adapters and parallel execution for check-it.

mod clippy;
mod clippy_config;
mod context;
mod custom;
mod executor;
mod item_end;
mod rustfmt;

pub use clippy::{parse_clippy_output, run_clippy};
pub use clippy_config::{EMBEDDED_CLIPPY_TOML, resolve_clippy_conf_dir, write_merged_clippy_toml};
pub use context::{AdapterContext, AdapterError};
pub use custom::run_custom_step;
pub use executor::execute_plan;
pub use item_end::item_end;
pub use rustfmt::{parse_rustfmt_output, run_rustfmt};
