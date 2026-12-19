//! OS boundary for paths, executable discovery, and command execution.

mod path;
mod platform_dirs;

pub use path::{canonicalize_or_lexical, normalize_lexical, normalize_relative_path};
pub use platform_dirs::{PlatformDirInputs, PlatformDirOverrides, PlatformDirs, TargetOs};
