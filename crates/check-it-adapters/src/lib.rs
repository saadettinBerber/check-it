//! External tool adapters and parallel execution for check-it.

pub mod cargo_mutants;
pub mod checkstyle;
pub mod clean_sensor;
mod clippy;
mod clippy_config;
mod context;
mod custom;
pub mod doctor;
pub mod error_prone;
mod executor;
mod item_end;
pub mod java_ast;
pub mod java_format;
pub mod law_of_demeter;
mod maven;
pub mod pit;
mod rustfmt;
pub mod sha256;
pub mod tool_catalog;

pub use clippy::{parse_clippy_output, run_clippy};
pub use clippy_config::{EMBEDDED_CLIPPY_TOML, resolve_clippy_conf_dir, write_merged_clippy_toml};
pub use context::{
    AdapterContext, AdapterError, JarLookup, legacy_java_check_dir, resolve_check_it_dir,
    resolve_tool_jar, write_file_idempotent_atomic,
};
pub use custom::run_custom_step;
pub use executor::{execute_plan, run_format_pass};
pub use item_end::item_end;
pub use rustfmt::{parse_rustfmt_output, run_rustfmt};
