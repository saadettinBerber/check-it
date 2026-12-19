//! Git repository, diff scope, and merge-base inspection over `CommandRunner`.

use std::path::{Path, PathBuf};

use check_it_core::{DiffScope, FileDiff};
use check_it_platform::{
    CommandOutput, CommandRunner, CommandSpec, SystemCommandRunner, canonicalize_or_lexical,
    normalize_relative_path,
};

use crate::diff::parse_unified_diff_hunks;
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
        let root_out = self.run_git(cwd, &["rev-parse", "--show-toplevel"])?;
        let worktree_root = canonicalize_or_lexical(Path::new(root_out.trim()));
        let dir_out = self.run_git(cwd, &["rev-parse", "--git-dir"])?;
        let git_dir = resolve_git_dir(cwd, dir_out.trim());
        Ok(GitRepoInfo {
            worktree_root,
            git_dir,
        })
    }

    /// Builds a `DiffScope` for tracked changes since `since` plus untracked files.
    pub fn diff_scope(&self, root: &Path, since: &str) -> Result<DiffScope, GitError> {
        let diff_out = self.run_git(
            root,
            &["diff", "-U0", "--relative", "--diff-filter=d", since, "--"],
        )?;
        let mut scope = build_tracked_scope(&diff_out)?;
        let untracked_out = self.run_git(root, &["ls-files", "--others", "--exclude-standard"])?;
        append_untracked_files(&mut scope, &untracked_out)?;
        Ok(scope)
    }

    /// Computes the merge base commit SHA between `HEAD` and `base_ref`.
    pub fn merge_base(&self, root: &Path, base_ref: &str) -> Result<String, GitError> {
        let out = self.run_git(root, &["merge-base", "HEAD", base_ref])?;
        Ok(out.trim().to_owned())
    }

    fn run_git_raw(&self, cwd: &Path, args: &[&str]) -> Result<CommandOutput, GitError> {
        let spec = git_command(cwd, args);
        Ok(self.runner.run(&spec)?)
    }

    fn run_git(&self, cwd: &Path, args: &[&str]) -> Result<String, GitError> {
        let output = self.run_git_raw(cwd, args)?;
        if output.exit_code != 0 {
            return Err(command_failed(args, &output));
        }
        Ok(output.stdout)
    }
}

impl GitInspector<'static> {
    /// Creates an inspector backed by the process-wide `SystemCommandRunner`.
    pub fn system() -> Self {
        Self::new(&SYSTEM_RUNNER)
    }
}

fn git_command(cwd: &Path, args: &[&str]) -> CommandSpec {
    CommandSpec::new("git")
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(["-c", "core.quotepath=false"])
        .args(args)
}

fn resolve_git_dir(cwd: &Path, raw: &str) -> PathBuf {
    let path = Path::new(raw);
    let absolute = if path.is_relative() {
        cwd.join(path)
    } else {
        path.to_path_buf()
    };
    canonicalize_or_lexical(&absolute)
}

fn build_tracked_scope(diff: &str) -> Result<DiffScope, GitError> {
    let hunks = parse_unified_diff_hunks(diff)?;
    let mut scope = DiffScope::new();
    for (path, ranges) in hunks {
        insert_scope_entry(&mut scope, &path, FileDiff::Tracked(ranges))?;
    }
    Ok(scope)
}

fn append_untracked_files(scope: &mut DiffScope, listing: &str) -> Result<(), GitError> {
    for raw_line in listing.lines() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.is_empty() {
            continue;
        }
        let path = normalize_relative_path(line);
        insert_scope_entry(scope, &path, FileDiff::WholeFile)?;
    }
    Ok(())
}

fn insert_scope_entry(scope: &mut DiffScope, path: &str, diff: FileDiff) -> Result<(), GitError> {
    scope
        .insert(path, diff)
        .map_err(|err| GitError::InvalidDiff {
            message: err.to_string(),
        })
}

fn command_failed(args: &[&str], output: &CommandOutput) -> GitError {
    let detail = output.stderr.trim();
    let message = if detail.is_empty() {
        format!("exit code {}", output.exit_code)
    } else {
        detail.to_owned()
    };
    GitError::CommandFailed {
        command: format!("git {}", args.join(" ")),
        message,
    }
}
