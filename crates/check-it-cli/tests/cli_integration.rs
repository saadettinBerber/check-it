use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_check-it");

struct TestEnv {
    _root: TempDir,
    repo: PathBuf,
    config_dir: PathBuf,
    temp_dir: PathBuf,
    stub_bin: PathBuf,
}

impl TestEnv {
    fn new() -> Self {
        let root = TempDir::new().expect("create temp root");
        let repo = root.path().join("repo");
        let config_dir = root.path().join("config");
        let temp_dir = root.path().join("temp");
        let stub_bin = root.path().join("bin");
        fs::create_dir_all(&repo).expect("create repo dir");
        fs::create_dir_all(&config_dir).expect("create config dir");
        fs::create_dir_all(&temp_dir).expect("create temp dir");
        fs::create_dir_all(&stub_bin).expect("create stub bin dir");
        let env = Self {
            _root: root,
            repo,
            config_dir,
            temp_dir,
            stub_bin,
        };
        env.install_cargo_stub();
        env.install_rustfmt_stub();
        env
    }

    fn init_git_repo(&self) {
        self.git(&["init"]);
        self.git(&["config", "user.email", "test@example.com"]);
        self.git(&["config", "user.name", "Test User"]);
        self.write_file(
            "Cargo.toml",
            "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        );
        self.write_file("src/lib.rs", "pub fn a() {}\npub fn b() {}\npub fn c() {}\n");
        self.git(&["add", "."]);
        self.git(&["commit", "-m", "chore: init"]);
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .current_dir(&self.repo)
            .args(args)
            .output()
            .expect("run git");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    fn git_dir(&self) -> PathBuf {
        let raw = self.git(&["rev-parse", "--git-dir"]);
        let path = PathBuf::from(raw);
        if path.is_relative() {
            self.repo.join(path)
        } else {
            path
        }
    }

    fn write_file(&self, rel: &str, content: &str) -> PathBuf {
        let full = self.repo.join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).expect("create parent dirs");
        }
        fs::write(&full, content).expect("write file");
        full
    }

    fn write_config(&self, dir: &Path, name: &str, content: &str) {
        fs::create_dir_all(dir).expect("create config parent");
        fs::write(dir.join(name), content).expect("write config file");
    }

    fn install_cargo_stub(&self) {
        let script = r#"#!/bin/sh
if [ -n "${STUB_RECORD_ARGS_FILE:-}" ]; then
  printf '%s\n' "$*" >> "$STUB_RECORD_ARGS_FILE"
fi
case "$1" in
  fmt)
    if [ -n "${STUB_RUSTFMT_OUT_FILE:-}" ] && [ -f "$STUB_RUSTFMT_OUT_FILE" ]; then
      cat "$STUB_RUSTFMT_OUT_FILE"
    fi
    exit "${STUB_RUSTFMT_EXIT:-0}"
    ;;
  clippy)
    if [ -n "${STUB_CLIPPY_JSON_FILE:-}" ] && [ -f "$STUB_CLIPPY_JSON_FILE" ]; then
      cat "$STUB_CLIPPY_JSON_FILE"
    fi
    exit "${STUB_CLIPPY_EXIT:-0}"
    ;;
  *)
    exit 0
    ;;
esac
"#;
        write_executable(&self.stub_bin.join("cargo"), script);
    }

    fn install_rustfmt_stub(&self) {
        write_executable(&self.stub_bin.join("rustfmt"), "#!/bin/sh\nexit 0\n");
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(BIN);
        let parent_path = std::env::var("PATH").unwrap_or_default();
        let path_val = format!("{}:{parent_path}", self.stub_bin.display());
        cmd.arg("--config-dir")
            .arg(&self.config_dir)
            .arg("--cwd")
            .arg(&self.repo)
            .env("PATH", path_val)
            .env("CHECK_IT_TEMP_DIR", &self.temp_dir)
            .env_remove("CARGO_TARGET_DIR");
        cmd
    }
}

#[cfg(unix)]
fn write_executable(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;

    fs::write(path, body).expect("write stub executable");
    let mut perms = fs::metadata(path).expect("stub metadata").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).expect("chmod stub");
}

#[cfg(not(unix))]
fn write_executable(path: &Path, body: &str) {
    fs::write(path, body).expect("write stub executable");
}

fn stdout_str(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr_str(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn clippy_diagnostic_line(level: &str, rule: &str, file: &str, line: usize, msg: &str) -> String {
    format!(
        r#"{{"reason":"compiler-message","target":{{"kind":["lib"]}},"message":{{"level":"{level}","code":{{"code":"clippy::{rule}"}},"message":"{msg}","spans":[{{"file_name":"{file}","line_start":{line},"is_primary":true}}]}}}}"#
    )
}

#[test]
fn runs_check_flow_with_class_since_and_strict_flags() {
    let env = TestEnv::new();
    env.init_git_repo();
    let base_commit = env.git(&["rev-parse", "HEAD"]);
    env.write_file(
        "src/lib.rs",
        "pub fn a() {}\npub fn b() {}\npub fn c_changed() {}\n",
    );
    env.git(&["add", "."]);
    env.git(&["commit", "-m", "chore: change line 3"]);

    let clippy_file = env.temp_dir.join("clippy.json");
    let warn_line = clippy_diagnostic_line(
        "warning",
        "wildcard_imports",
        "src/lib.rs",
        1,
        "wildcard import on untouched line",
    );
    fs::write(&clippy_file, format!("{warn_line}\n")).expect("write clippy fixture");

    let changed_only = env
        .command()
        .args(["check", "--since", &base_commit, "--strict"])
        .env("STUB_CLIPPY_JSON_FILE", &clippy_file)
        .output()
        .expect("run changed-lines check");
    assert_eq!(changed_only.status.code(), Some(0), "stderr: {}", stderr_str(&changed_only));
    assert!(stdout_str(&changed_only).contains("OK"), "stdout: {}", stdout_str(&changed_only));

    let whole_file = env
        .command()
        .args(["check", "--class", "--since", &base_commit, "--strict"])
        .env("STUB_CLIPPY_JSON_FILE", &clippy_file)
        .output()
        .expect("run --class --strict check");
    assert_eq!(whole_file.status.code(), Some(1), "stderr: {}", stderr_str(&whole_file));
    let out = stdout_str(&whole_file);
    assert!(out.contains("src/lib.rs"), "stdout: {out}");
    assert!(out.contains("wildcard_imports"), "stdout: {out}");
    assert_eq!(stderr_str(&whole_file), "");
}

#[test]
fn runs_named_custom_flow_without_requiring_git_when_not_diff_scoped() {
    let env = TestEnv::new();
    let config = r#"schema_version: 1
steps:
  echo_ok:
    kind: custom
    argv: ["sh", "-c", "printf hello"]
    requires: ["sh"]
flows:
  greet:
    diff_scoped: false
    serial: ["echo_ok"]
"#;
    env.write_config(&env.repo, ".check-it.yaml", config);

    let output = env
        .command()
        .args(["run", "greet"])
        .output()
        .expect("run custom flow outside git");

    assert_eq!(output.status.code(), Some(0), "stderr: {}", stderr_str(&output));
    assert!(stdout_str(&output).contains("OK"), "stdout: {}", stdout_str(&output));
    assert_eq!(stderr_str(&output), "");
}

#[test]
fn reports_missing_required_tool_with_step_and_layer_on_stderr_exit_two() {
    let env = TestEnv::new();
    env.init_git_repo();
    let missing_tool = "definitely-missing-check-it-tool-xyz";
    let config = format!(
        r#"schema_version: 1
steps:
  custom_lint:
    kind: custom
    argv: ["{missing_tool}"]
    requires: ["{missing_tool}"]
flows:
  custom_check:
    diff_scoped: false
    serial: ["custom_lint"]
"#
    );
    env.write_config(&env.git_dir(), "check-it.yaml", &config);

    let output = env
        .command()
        .args(["run", "custom_check"])
        .output()
        .expect("run flow with missing tool");

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout_str(&output), "");
    let err = stderr_str(&output);
    assert!(err.contains(missing_tool), "stderr: {err}");
    assert!(err.contains("custom_lint"), "stderr: {err}");
    assert!(
        err.to_ascii_lowercase().contains("git-dir")
            || err.to_ascii_lowercase().contains("worktree"),
        "stderr: {err}"
    );
}
