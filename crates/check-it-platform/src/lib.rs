//! OS boundary for paths, executable discovery, and command execution.

mod command;
mod executable;
mod path;
mod platform_dirs;

pub use command::{CommandOutput, CommandRunner, CommandSpec, PlatformError, SystemCommandRunner};
pub use executable::{
    augmented_path_env, default_search_dirs, find_executable, find_executable_in_dirs,
};
pub use path::{canonicalize_or_lexical, normalize_lexical, normalize_relative_path};
pub use platform_dirs::{PlatformDirInputs, PlatformDirOverrides, PlatformDirs, TargetOs};
