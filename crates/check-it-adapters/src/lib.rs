//! External tool adapters and parallel execution for check-it.

mod context;
mod rustfmt;

pub use context::{AdapterContext, AdapterError};
pub use rustfmt::{parse_rustfmt_output, run_rustfmt};
