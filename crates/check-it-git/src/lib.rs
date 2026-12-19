//! Git inspection for diff scopes, worktree roots, and merge bases.

mod diff;
mod error;
mod inspector;

pub use diff::parse_unified_diff_hunks;
pub use error::GitError;
pub use inspector::{BaseBranch, GitInspector, GitRepoInfo};
