//! Typed errors returned by the Git inspection boundary.

use std::path::PathBuf;

use check_it_platform::PlatformError;

/// Errors produced while inspecting Git repositories, diffs, or revisions.
#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("not a git repository: {path}")]
    NotARepository { path: PathBuf },
    #[error("invalid git revision: {rev}")]
    InvalidRevision { rev: String },
    #[error("no default base branch found (tried origin/HEAD, main, master)")]
    NoBaseBranch,
    #[error("invalid unified diff: {message}")]
    InvalidDiff { message: String },
    #[error("git command failed ({command}): {message}")]
    CommandFailed { command: String, message: String },
    #[error(transparent)]
    Platform(#[from] PlatformError),
}
