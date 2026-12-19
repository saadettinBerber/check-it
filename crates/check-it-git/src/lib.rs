//! Git inspection for diff scopes, worktree roots, and merge bases.

mod diff;
mod error;

pub use diff::parse_unified_diff_hunks;
pub use error::GitError;
