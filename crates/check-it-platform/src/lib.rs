//! OS boundary for paths, executable discovery, and command execution.

mod path;

pub use path::{canonicalize_or_lexical, normalize_lexical, normalize_relative_path};
