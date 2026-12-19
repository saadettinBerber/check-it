//! Shared adapter context, error types, and path/message helpers.

use std::path::{Path, PathBuf};

use check_it_core::{CoreError, StepSpec, ToolOutcome};
use check_it_platform::{CommandOutput, CommandSpec, normalize_relative_path};

/// Filesystem roots supplied to adapters without relying on process globals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterContext {
    pub workspace_root: PathBuf,
    pub target_dir: Option<PathBuf>,
    pub git_dir: Option<PathBuf>,
    pub temp_dir: PathBuf,
}

/// Typed errors returned by fallible adapter helpers such as config merging.
#[derive(Debug, thiserror::Error)]
pub enum AdapterError {
    #[error("failed to parse clippy.toml: {0}")]
    InvalidClippyToml(#[from] toml::de::Error),
    #[error("failed to serialize clippy.toml: {0}")]
    SerializeClippyToml(#[from] toml::ser::Error),
    #[error("filesystem error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid finding path {path}: {source}")]
    InvalidPath {
        path: String,
        #[source]
        source: CoreError,
    },
}

pub(crate) fn relative_to_workspace(workspace_root: &Path, raw: &str) -> String {
    let normalized = normalize_relative_path(raw.trim());
    let root = normalize_relative_path(&workspace_root.to_string_lossy());
    strip_workspace_prefix(&normalized, &root)
}

pub(crate) fn apply_step_env(mut spec: CommandSpec, step: &StepSpec) -> CommandSpec {
    for (key, value) in &step.env {
        spec = spec.env(key, value);
    }
    spec
}

pub(crate) fn env_error(tool: &str, message: String) -> ToolOutcome {
    ToolOutcome::EnvironmentError {
        tool: tool.to_owned(),
        message,
    }
}

pub(crate) fn concise_failure_message(output: &CommandOutput, fallback: String) -> String {
    first_non_empty_line(&output.stderr)
        .or_else(|| first_non_empty_line(&output.stdout))
        .map(str::to_owned)
        .unwrap_or(fallback)
}

fn strip_workspace_prefix(path: &str, root: &str) -> String {
    if root.is_empty() || root == "." {
        return path.to_owned();
    }
    if root == "/" {
        return path.strip_prefix('/').unwrap_or(path).to_owned();
    }
    let with_slash = format!("{root}/");
    path.strip_prefix(&with_slash).unwrap_or(path).to_owned()
}

fn first_non_empty_line(stream: &str) -> Option<&str> {
    stream.lines().map(str::trim).find(|line| !line.is_empty())
}
