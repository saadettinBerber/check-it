use std::fs;
use std::path::{Path, PathBuf};

use check_it_core::{FileDiff, LineRange};
use check_it_git::GitInspector;
use check_it_platform::{
    CommandRunner, CommandSpec, SystemCommandRunner, canonicalize_or_lexical,
};
use tempfile::TempDir;

struct IsolatedGitRunner {
    inner: SystemCommandRunner,
}

impl CommandRunner for IsolatedGitRunner {
    fn run(
        &self,
        spec: &CommandSpec,
    ) -> Result<check_it_platform::CommandOutput, check_it_platform::PlatformError> {
        let mut isolated = spec.clone();
        isolated
            .env
            .insert("GIT_CONFIG_GLOBAL".into(), "/dev/null".into());
        isolated.env.insert("GIT_CONFIG_NOSYSTEM".into(), "1".into());
        isolated
            .env
            .insert("GIT_TERMINAL_PROMPT".into(), "0".into());
        isolated
            .env
            .insert("GIT_AUTHOR_NAME".into(), "Test User".into());
        isolated
            .env
            .insert("GIT_AUTHOR_EMAIL".into(), "test@example.com".into());
        isolated
            .env
            .insert("GIT_COMMITTER_NAME".into(), "Test User".into());
        isolated
            .env
            .insert("GIT_COMMITTER_EMAIL".into(), "test@example.com".into());
        let mut args = vec![
            "-c".into(),
            "core.hooksPath=/dev/null".into(),
            "-c".into(),
            "commit.gpgsign=false".into(),
        ];
        args.extend(isolated.args);
        isolated.args = args;
        self.inner.run(&isolated)
    }
}

fn isolated_runner() -> IsolatedGitRunner {
    IsolatedGitRunner {
        inner: SystemCommandRunner,
    }
}

fn run_git(dir: &Path, args: &[&str]) -> String {
    let spec = CommandSpec::new("git").current_dir(dir).args(args);
    let output = isolated_runner().run(&spec).expect("git command runs");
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

#[test]
fn collects_tracked_and_untracked_files_relative_to_worktree_root() {
    let temp = TempDir::new().expect("tempdir");
    init_repo(temp.path());
    write_file(temp.path(), "src/lib.rs", "fn a() {}\nfn b() {}\n");
    commit_all(temp.path(), "initial");
    write_file(temp.path(), "src/lib.rs", "fn a() {}\nfn b_mod() {}\n");
    write_file(temp.path(), "src/new.rs", "pub fn added() {}\n");
    let runner = isolated_runner();
    let inspector = GitInspector::new(&runner);

    let info = inspector
        .repo_info(&temp.path().join("src"))
        .expect("repo info");
    let scope = inspector
        .diff_scope(&info.worktree_root, "HEAD")
        .expect("diff scope");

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
    let main_repo = temp.path().join("main");
    let linked_wt = temp.path().join("linked");
    fs::create_dir_all(&main_repo).expect("create main repo dir");
    init_repo(&main_repo);
    write_file(&main_repo, "README.md", "hello\n");
    commit_all(&main_repo, "initial");
    let wt_arg = linked_wt.to_string_lossy().into_owned();
    run_git(
        &main_repo,
        &["worktree", "add", "-b", "feature", &wt_arg],
    );
    let runner = isolated_runner();
    let inspector = GitInspector::new(&runner);

    let main_info = inspector.repo_info(&main_repo).expect("main info");
    let linked_info = inspector.repo_info(&linked_wt).expect("linked info");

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
    write_file(temp.path(), "a.txt", "base\n");
    let base_sha = commit_all(temp.path(), "base");
    run_git(temp.path(), &["checkout", "-b", "topic"]);
    write_file(temp.path(), "topic.txt", "topic\n");
    commit_all(temp.path(), "topic commit");
    run_git(temp.path(), &["checkout", "main"]);
    write_file(temp.path(), "main.txt", "main\n");
    commit_all(temp.path(), "main commit");
    let runner = isolated_runner();
    let inspector = GitInspector::new(&runner);

    let merge_base = inspector
        .merge_base(temp.path(), "topic")
        .expect("merge base");

    assert_eq!(merge_base, base_sha);
}
