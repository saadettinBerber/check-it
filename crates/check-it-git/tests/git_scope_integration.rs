use std::fs;
use std::path::{Path, PathBuf};

use check_it_core::{FileDiff, LineRange};
use check_it_git::{BaseBranch, GitError, GitInspector};
use check_it_platform::{
    CommandOutput, CommandRunner, CommandSpec, PlatformError, SystemCommandRunner,
    canonicalize_or_lexical,
};
use tempfile::TempDir;

static ISOLATED_RUNNER: IsolatedGitRunner = IsolatedGitRunner;

struct IsolatedGitRunner;

impl CommandRunner for IsolatedGitRunner {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, PlatformError> {
        let mut isolated = spec.clone();
        apply_isolation_env(&mut isolated);
        prepend_isolation_flags(&mut isolated);
        SystemCommandRunner.run(&isolated)
    }
}

fn apply_isolation_env(spec: &mut CommandSpec) {
    for (key, value) in [
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_AUTHOR_NAME", "Test User"),
        ("GIT_AUTHOR_EMAIL", "test@example.com"),
        ("GIT_COMMITTER_NAME", "Test User"),
        ("GIT_COMMITTER_EMAIL", "test@example.com"),
    ] {
        spec.env.insert(key.into(), value.into());
    }
}

fn prepend_isolation_flags(spec: &mut CommandSpec) {
    let mut args = vec![
        "-c".into(),
        "core.hooksPath=/dev/null".into(),
        "-c".into(),
        "commit.gpgsign=false".into(),
    ];
    args.append(&mut spec.args);
    spec.args = args;
}

fn inspector() -> GitInspector<'static> {
    GitInspector::new(&ISOLATED_RUNNER)
}

fn run_git(dir: &Path, args: &[&str]) -> String {
    let spec = CommandSpec::new("git").current_dir(dir).args(args);
    let output = ISOLATED_RUNNER.run(&spec).expect("git command runs");
    assert_eq!(
        output.exit_code, 0,
        "git {:?} failed: {}",
        args, output.stderr
    );
    output.stdout.trim().to_owned()
}

fn init_repo(dir: &Path) {
    run_git(dir, &["init", "-b", "main"]);
}

fn write_file(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, content).expect("write test file");
}

fn commit_all(root: &Path, message: &str) -> String {
    run_git(root, &["add", "."]);
    run_git(root, &["commit", "-m", message]);
    run_git(root, &["rev-parse", "HEAD"])
}

fn range(start: usize, end: usize) -> LineRange {
    LineRange::new(start, end).expect("valid range")
}

fn canonical(path: &Path) -> PathBuf {
    canonicalize_or_lexical(path)
}

fn commit_file(root: &Path, rel: &str, content: &str) -> String {
    write_file(root, rel, content);
    commit_all(root, &format!("commit {rel}"))
}

fn init_committed_repo(dir: &Path, rel: &str, content: &str) -> String {
    init_repo(dir);
    commit_file(dir, rel, content)
}

#[test]
fn collects_tracked_and_untracked_files_relative_to_worktree_root() {
    let temp = TempDir::new().expect("tempdir");
    init_committed_repo(temp.path(), "src/lib.rs", "fn a() {}\nfn b() {}\n");
    write_file(temp.path(), "src/lib.rs", "fn a() {}\nfn b_mod() {}\n");
    write_file(temp.path(), "src/new.rs", "pub fn added() {}\n");
    let git = inspector();

    let info = git.repo_info(&temp.path().join("src")).expect("info");
    let scope = git.diff_scope(&info.worktree_root, "HEAD").expect("scope");

    assert_eq!(info.worktree_root, canonical(temp.path()));
    assert_eq!(scope.file_count(), 2);
    assert_eq!(
        scope.get("src/lib.rs"),
        Some(&FileDiff::Tracked(vec![range(2, 2)]))
    );
    assert_eq!(scope.get("src/new.rs"), Some(&FileDiff::WholeFile));
}

#[test]
fn resolves_distinct_git_dir_for_linked_worktree() {
    let temp = TempDir::new().expect("tempdir");
    let (main_repo, linked_wt) = (temp.path().join("main"), temp.path().join("linked"));
    fs::create_dir_all(&main_repo).expect("create main repo dir");
    init_committed_repo(&main_repo, "README.md", "hello\n");
    let wt_arg = linked_wt.to_string_lossy().into_owned();
    run_git(&main_repo, &["worktree", "add", "-b", "feature", &wt_arg]);
    let git = inspector();

    let main_info = git.repo_info(&main_repo).expect("main info");
    let linked_info = git.repo_info(&linked_wt).expect("linked info");

    assert_eq!(main_info.worktree_root, canonical(&main_repo));
    assert_eq!(linked_info.worktree_root, canonical(&linked_wt));
    assert_eq!(main_info.git_dir, canonical(&main_repo.join(".git")));
    assert_ne!(linked_info.git_dir, main_info.git_dir);
    assert!(linked_info.git_dir.starts_with(&main_info.git_dir));
}

#[test]
fn computes_merge_base_between_branch_and_head() {
    let temp = TempDir::new().expect("tempdir");
    init_repo(temp.path());
    let base_sha = commit_file(temp.path(), "a.txt", "base\n");
    run_git(temp.path(), &["checkout", "-b", "topic"]);
    commit_file(temp.path(), "topic.txt", "topic\n");
    run_git(temp.path(), &["checkout", "main"]);
    commit_file(temp.path(), "main.txt", "main\n");

    let merge_base = inspector()
        .merge_base(temp.path(), "topic")
        .expect("merge base");

    assert_eq!(merge_base, base_sha);
}

#[test]
fn empty_repo_before_first_commit_treats_untracked_files_as_new() {
    let temp = TempDir::new().expect("tempdir");
    init_repo(temp.path());
    write_file(temp.path(), "src/main.rs", "fn main() {}\n");
    write_file(temp.path(), "notes/todo.txt", "item\n");

    let scope = inspector()
        .diff_scope(temp.path(), "HEAD")
        .expect("unborn repo scope");

    assert_eq!(scope.file_count(), 2);
    assert_eq!(scope.get("src/main.rs"), Some(&FileDiff::WholeFile));
    assert_eq!(scope.get("notes/todo.txt"), Some(&FileDiff::WholeFile));
}

#[test]
fn invalid_since_commit_returns_typed_error() {
    let temp = TempDir::new().expect("tempdir");
    init_committed_repo(temp.path(), "src/lib.rs", "fn a() {}\n");

    let err = inspector()
        .diff_scope(temp.path(), "nonexistent-rev-abc123")
        .expect_err("invalid revision should fail");

    assert!(matches!(
        err,
        GitError::InvalidRevision { ref rev } if rev == "nonexistent-rev-abc123"
    ));
}

#[test]
fn outside_git_repo_returns_not_a_repository_error() {
    let temp = TempDir::new().expect("tempdir");

    let err = inspector()
        .repo_info(temp.path())
        .expect_err("directory outside git repo should fail");

    assert!(matches!(
        err,
        GitError::NotARepository { ref path } if path == temp.path()
    ));
}

#[test]
fn resolves_explicit_base_branch_merge_base() {
    let temp = TempDir::new().expect("tempdir");
    init_repo(temp.path());
    let base_sha = commit_file(temp.path(), "base.txt", "base\n");
    run_git(temp.path(), &["checkout", "-b", "topic"]);
    commit_file(temp.path(), "topic.txt", "topic\n");

    let resolved = inspector()
        .resolve_base_branch(temp.path(), Some("main"))
        .expect("explicit base branch resolves");

    assert_eq!(
        resolved,
        BaseBranch {
            reference: "main".to_owned(),
            sha: base_sha,
        }
    );
    let err = inspector()
        .resolve_base_branch(temp.path(), Some("missing-branch"))
        .expect_err("invalid explicit branch fails");
    assert!(matches!(
        err,
        GitError::InvalidRevision { ref rev } if rev == "missing-branch"
    ));
    let outside = TempDir::new().expect("outside tempdir");
    let not_repo = inspector()
        .resolve_base_branch(outside.path(), Some("main"))
        .expect_err("outside repo fails");
    assert!(matches!(not_repo, GitError::NotARepository { .. }));
}

#[test]
fn auto_detects_default_base_branch_or_returns_no_base_branch() {
    let temp = TempDir::new().expect("tempdir");
    init_repo(temp.path());
    let base_sha = commit_file(temp.path(), "base.txt", "base\n");
    run_git(temp.path(), &["checkout", "-b", "topic"]);
    commit_file(temp.path(), "topic.txt", "topic\n");
    assert_resolved_default(temp.path(), "main", &base_sha);
    run_git(temp.path(), &["branch", "-m", "main", "master"]);
    assert_resolved_default(temp.path(), "master", &base_sha);
    run_git(
        temp.path(),
        &["update-ref", "refs/remotes/origin/main", &base_sha],
    );
    run_git(
        temp.path(),
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    assert_resolved_default(temp.path(), "origin/HEAD", &base_sha);
    run_git(
        temp.path(),
        &["symbolic-ref", "--delete", "refs/remotes/origin/HEAD"],
    );
    run_git(temp.path(), &["branch", "-D", "master"]);
    let err = inspector()
        .resolve_base_branch(temp.path(), None)
        .expect_err("missing default branch fails");
    assert!(matches!(err, GitError::NoBaseBranch));
}

#[test]
fn resolve_base_branch_handles_unborn_head_cleanly() {
    let temp = TempDir::new().expect("tempdir");
    init_repo(temp.path());

    let err = inspector()
        .resolve_base_branch(temp.path(), None)
        .expect_err("unborn HEAD fails cleanly");

    assert!(matches!(err, GitError::InvalidRevision { ref rev } if rev == "HEAD"));
}

#[test]
fn diff_scope_disables_rename_detection() {
    let temp = TempDir::new().expect("tempdir");
    init_committed_repo(
        temp.path(),
        "old.rs",
        "fn keep_line_one() {}\nfn keep_line_two() {}\nfn keep_line_three() {}\n",
    );
    run_git(temp.path(), &["mv", "old.rs", "new.rs"]);
    commit_all(temp.path(), "rename old.rs to new.rs");

    let scope = inspector()
        .diff_scope(temp.path(), "HEAD~1")
        .expect("scope without rename detection");

    assert_eq!(
        scope.get("new.rs"),
        Some(&FileDiff::Tracked(vec![range(1, 3)]))
    );
    assert_eq!(scope.get("old.rs"), None);
}

fn assert_resolved_default(root: &Path, expected_ref: &str, expected_sha: &str) {
    let resolved = inspector()
        .resolve_base_branch(root, None)
        .expect("default base branch resolves");
    assert_eq!(
        resolved,
        BaseBranch {
            reference: expected_ref.to_owned(),
            sha: expected_sha.to_owned(),
        }
    );
}
