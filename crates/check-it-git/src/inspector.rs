//! Git repository, diff scope, and merge-base inspection over `CommandRunner`.

use std::path::{Path, PathBuf};

use check_it_core::{DiffScope, FileDiff};
use check_it_platform::{
    CommandOutput, CommandRunner, CommandSpec, SystemCommandRunner, canonicalize_or_lexical,
    normalize_relative_path,
};

use crate::diff::{parse_unified_diff_hunks, strip_cr};
use crate::error::GitError;

static SYSTEM_RUNNER: SystemCommandRunner = SystemCommandRunner;
const DEFAULT_BASE_REFS: [&str; 3] = ["origin/HEAD", "main", "master"];

/// Normalized root and metadata directories for a Git working tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRepoInfo {
    pub worktree_root: PathBuf,
    pub git_dir: PathBuf,
}

/// Resolved base branch reference and its merge-base commit SHA with `HEAD`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseBranch {
    pub reference: String,
    pub sha: String,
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
        let root_args = ["rev-parse", "--show-toplevel"];
        let root_out = self.run_git_raw(cwd, &root_args)?;
        if root_out.exit_code != 0 {
            return Err(classify_repo_error(cwd, &root_args, &root_out));
        }
        let worktree_root = canonicalize_or_lexical(Path::new(root_out.stdout.trim()));
        let dir_out = self.run_git(cwd, &["rev-parse", "--git-dir"])?;
        let git_dir = resolve_git_dir(cwd, dir_out.trim());
        Ok(GitRepoInfo {
            worktree_root,
            git_dir,
        })
    }

    /// Builds a `DiffScope` for tracked changes since `since` plus untracked files.
    pub fn diff_scope(&self, root: &Path, since: &str) -> Result<DiffScope, GitError> {
        let mut scope = self.tracked_scope_since(root, since)?;
        let untracked_out = self.run_git(root, &["ls-files", "--others", "--exclude-standard"])?;
        append_untracked_files(&mut scope, &untracked_out)?;
        Ok(scope)
    }

    fn tracked_scope_since(&self, root: &Path, since: &str) -> Result<DiffScope, GitError> {
        if self.has_commit(root, since)? {
            let args = [
                "diff",
                "-U0",
                "--relative",
                "--no-renames",
                "--diff-filter=d",
                since,
                "--",
            ];
            let diff_out = self.run_git(root, &args)?;
            return build_tracked_scope(&diff_out);
        }
        if since == "HEAD" {
            return Ok(DiffScope::new());
        }
        Err(GitError::InvalidRevision {
            rev: since.to_owned(),
        })
    }

    fn has_commit(&self, root: &Path, rev: &str) -> Result<bool, GitError> {
        let commit_ref = format!("{rev}^{{commit}}");
        let output = self.run_git_raw(root, &["rev-parse", "--verify", "--quiet", &commit_ref])?;
        if output.exit_code == 0 {
            return Ok(true);
        }
        if is_not_a_repository(&output) {
            return Err(GitError::NotARepository {
                path: root.to_path_buf(),
            });
        }
        Ok(false)
    }

    /// Computes the merge base commit SHA between `HEAD` and `base_ref`.
    pub fn merge_base(&self, root: &Path, base_ref: &str) -> Result<String, GitError> {
        let out = self.run_git(root, &["merge-base", "HEAD", base_ref])?;
        Ok(out.trim().to_owned())
    }

    /// Resolves `explicit` or auto-detects `origin/HEAD`, `main`, or `master`.
    pub fn resolve_base_branch(
        &self,
        root: &Path,
        explicit: Option<&str>,
    ) -> Result<BaseBranch, GitError> {
        if !self.has_commit(root, "HEAD")? {
            return Err(GitError::InvalidRevision {
                rev: "HEAD".to_owned(),
            });
        }
        match explicit {
            Some(reference) => self.resolve_explicit_base(root, reference),
            None => self.resolve_default_base(root),
        }
    }

    fn resolve_explicit_base(&self, root: &Path, reference: &str) -> Result<BaseBranch, GitError> {
        if !self.has_commit(root, reference)? {
            return Err(GitError::InvalidRevision {
                rev: reference.to_owned(),
            });
        }
        self.build_base_branch(root, reference)
    }

    fn resolve_default_base(&self, root: &Path) -> Result<BaseBranch, GitError> {
        for reference in DEFAULT_BASE_REFS {
            if self.has_commit(root, reference)? {
                return self.build_base_branch(root, reference);
            }
        }
        Err(GitError::NoBaseBranch)
    }

    fn build_base_branch(&self, root: &Path, reference: &str) -> Result<BaseBranch, GitError> {
        let sha = self.merge_base(root, reference)?;
        Ok(BaseBranch {
            reference: reference.to_owned(),
            sha,
        })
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
        let line = strip_cr(raw_line);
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

fn is_not_a_repository(output: &CommandOutput) -> bool {
    output
        .stderr
        .to_ascii_lowercase()
        .contains("not a git repository")
}

fn classify_repo_error(cwd: &Path, args: &[&str], output: &CommandOutput) -> GitError {
    if is_not_a_repository(output) {
        return GitError::NotARepository {
            path: cwd.to_path_buf(),
        };
    }
    command_failed(args, output)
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
