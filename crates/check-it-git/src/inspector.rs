//! Git repository, diff scope, and merge-base inspection over `CommandRunner`.

use std::path::{Path, PathBuf};

use check_it_core::DiffScope;
use check_it_platform::{CommandRunner, SystemCommandRunner};

use crate::error::GitError;

static SYSTEM_RUNNER: SystemCommandRunner = SystemCommandRunner;

/// Normalized root and metadata directories for a Git working tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRepoInfo {
    pub worktree_root: PathBuf,
    pub git_dir: PathBuf,
}

/// Inspects Git repositories through an injected `CommandRunner`.
pub struct GitInspector<'a> {
    runner: &'a dyn CommandRunner,
}

impl<'a> GitInspector<'a> {
    /// Creates an inspector backed by the supplied `runner`.
    pub fn new(runner: &'a dyn CommandRunner) -> Self {
        Self { runner }
    }

    /// Queries the worktree root and `.git` directory containing `cwd`.
    pub fn repo_info(&self, cwd: &Path) -> Result<GitRepoInfo, GitError> {
        let _ = (self.runner, cwd);
        Err(GitError::CommandFailed {
            command: "git rev-parse".to_owned(),
            message: "not implemented".to_owned(),
        })
    }

    /// Builds a `DiffScope` for tracked changes since `since` plus untracked files.
    pub fn diff_scope(&self, root: &Path, since: &str) -> Result<DiffScope, GitError> {
        let _ = (self.runner, root, since);
        Err(GitError::CommandFailed {
            command: "git diff".to_owned(),
            message: "not implemented".to_owned(),
        })
    }

    /// Computes the merge base commit SHA between `HEAD` and `base_ref`.
    pub fn merge_base(&self, root: &Path, base_ref: &str) -> Result<String, GitError> {
        let _ = (self.runner, root, base_ref);
        Err(GitError::CommandFailed {
            command: "git merge-base".to_owned(),
            message: "not implemented".to_owned(),
        })
    }
}

impl GitInspector<'static> {
    /// Creates an inspector backed by the process-wide `SystemCommandRunner`.
    pub fn system() -> Self {
        Self::new(&SYSTEM_RUNNER)
    }
}
