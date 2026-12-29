use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_check-it");
const CARGO_STUB: &str = r#"#!/bin/sh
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
  *) exit 0 ;;
esac
"#;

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
        let env = Self {
            repo: make_dir(root.path().join("repo")),
            config_dir: make_dir(root.path().join("config")),
            temp_dir: make_dir(root.path().join("temp")),
            stub_bin: make_dir(root.path().join("bin")),
            _root: root,
        };
        env.install_stubs();
        env
    }

    fn init_git_repo(&self) {
        self.git(&["init"]);
        self.git(&["config", "user.email", "test@example.com"]);
        self.git(&["config", "user.name", "Test User"]);
        let manifest = "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n";
        self.write_file("Cargo.toml", manifest);
        self.write_file(
            "src/lib.rs",
            "pub fn a() {}\npub fn b() {}\npub fn c() {}\n",
        );
        self.git(&["add", "."]);
        self.git(&["commit", "-m", "chore: init"]);
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .current_dir(&self.repo)
            .args(args)
            .output()
            .expect("run git");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "git {args:?} failed: {stderr}");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    fn git_dir(&self) -> PathBuf {
        let raw = PathBuf::from(self.git(&["rev-parse", "--git-dir"]));
        if raw.is_relative() {
            self.repo.join(raw)
        } else {
            raw
        }
    }

    fn write_file(&self, rel: &str, content: &str) -> PathBuf {
        write_text(&self.repo.join(rel), content)
    }

    fn write_config_at(&self, path: PathBuf, content: &str) {
        write_text(&path, content);
    }

    fn install_stubs(&self) {
        write_executable(&self.stub_bin.join("cargo"), CARGO_STUB);
        write_executable(&self.stub_bin.join("rustfmt"), "#!/bin/sh\nexit 0\n");
        write_executable(&self.stub_bin.join("cargo-clippy"), "#!/bin/sh\nexit 0\n");
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(BIN);
        let parent_path = std::env::var("PATH").unwrap_or_default();
        let path_val = format!("{}:{parent_path}", self.stub_bin.display());
        cmd.args(["--config-dir"])
            .arg(&self.config_dir)
            .args(["--cwd"])
            .arg(&self.repo)
            .env("PATH", path_val)
            .env("CHECK_IT_TEMP_DIR", &self.temp_dir)
            .env_remove("CARGO_TARGET_DIR");
        cmd
    }

    fn write_clippy_fixture(&self, lines: &[String]) -> PathBuf {
        let path = self.temp_dir.join("clippy.json");
        write_text(&path, &format!("{}\n", lines.join("\n")))
    }
}

struct ClippyDiag<'a> {
    level: &'a str,
    rule: &'a str,
    file: &'a str,
    line: usize,
    message: &'a str,
}

impl ClippyDiag<'_> {
    fn to_json_line(&self) -> String {
        format!(
            r#"{{"reason":"compiler-message","target":{{"kind":["lib"]}},"message":{{"level":"{}","code":{{"code":"clippy::{}"}},"message":"{}","spans":[{{"file_name":"{}","line_start":{},"is_primary":true}}]}}}}"#,
            self.level, self.rule, self.message, self.file, self.line
        )
    }
}

fn make_dir(path: PathBuf) -> PathBuf {
    fs::create_dir_all(&path).expect("create dir");
    path
}

fn write_text(path: &Path, content: &str) -> PathBuf {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, content).expect("write file");
    path.to_path_buf()
}

#[cfg(unix)]
fn write_executable(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;

    write_text(path, body);
    let mut perms = fs::metadata(path).expect("stub metadata").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).expect("chmod stub");
}

#[cfg(not(unix))]
fn write_executable(path: &Path, body: &str) {
    write_text(path, body);
}

fn stdout_str(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr_str(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn setup_changed_line_repo() -> (TestEnv, String, PathBuf) {
    let env = TestEnv::new();
    env.init_git_repo();
    let base = env.git(&["rev-parse", "HEAD"]);
    env.write_file(
        "src/lib.rs",
        "pub fn a() {}\npub fn b() {}\npub fn c_changed() {}\n",
    );
    env.git(&["add", "."]);
    env.git(&["commit", "-m", "chore: change line 3"]);
    let warn = ClippyDiag {
        level: "warning",
        rule: "print_stdout",
        file: "src/lib.rs",
        line: 1,
        message: "print_stdout on untouched line",
    };
    let fixture = env.write_clippy_fixture(&[warn.to_json_line()]);
    (env, base, fixture)
}

fn run_check_with_fixture(env: &TestEnv, args: &[&str], fixture: &Path) -> Output {
    env.command()
        .args(args)
        .env("STUB_CLIPPY_JSON_FILE", fixture)
        .output()
        .expect("run check-it check")
}

#[test]
fn runs_check_flow_with_class_since_and_strict_flags() {
    let (env, base, fixture) = setup_changed_line_repo();
    let changed_only =
        run_check_with_fixture(&env, &["check", "--since", &base, "--strict"], &fixture);
    assert_eq!(changed_only.status.code(), Some(0));
    assert!(stdout_str(&changed_only).contains("OK"));

    let class_args = ["check", "--class", "--since", &base, "--strict"];
    let whole_file = run_check_with_fixture(&env, &class_args, &fixture);
    assert_eq!(whole_file.status.code(), Some(1));
    assert!(stdout_str(&whole_file).contains("src/lib.rs"));
    assert!(stdout_str(&whole_file).contains("print_stdout"));
    assert_eq!(stderr_str(&whole_file), "");
}

#[test]
fn runs_named_custom_flow_without_requiring_git_when_not_diff_scoped() {
    let env = TestEnv::new();
    let config = "schema_version: 1\nsteps:\n  echo_ok:\n    kind: custom\n    argv: [\"sh\", \"-c\", \"printf hello\"]\n    requires: [\"sh\"]\nflows:\n  greet:\n    diff_scoped: false\n    serial: [\"echo_ok\"]\n";
    env.write_config_at(env.repo.join(".check-it.yaml"), config);

    let output = env.command().args(["run", "greet"]).output().expect("run");

    assert_eq!(output.status.code(), Some(0), "{}", stderr_str(&output));
    assert!(stdout_str(&output).contains("OK"));
    assert_eq!(stderr_str(&output), "");
}

#[test]
fn reports_missing_required_tool_with_step_and_layer_on_stderr_exit_two() {
    let env = TestEnv::new();
    env.init_git_repo();
    let tool = "definitely-missing-check-it-tool-xyz";
    let config = format!(
        "schema_version: 1\nsteps:\n  custom_lint:\n    kind: custom\n    argv: [\"{tool}\"]\n    requires: [\"{tool}\"]\nflows:\n  custom_check:\n    diff_scoped: false\n    serial: [\"custom_lint\"]\n"
    );
    env.write_config_at(env.git_dir().join("check-it.yaml"), &config);

    let output = env
        .command()
        .args(["run", "custom_check"])
        .output()
        .expect("run");
    let err = stderr_str(&output);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout_str(&output), "");
    assert!(err.contains(tool) && err.contains("custom_lint"), "{err}");
    assert!(err.to_ascii_lowercase().contains("git-dir"), "{err}");
}

fn setup_edited_repo_with_diags(diags: &[ClippyDiag<'_>]) -> (TestEnv, PathBuf) {
    let env = TestEnv::new();
    env.init_git_repo();
    env.write_file("src/lib.rs", "pub fn a_changed() {}\npub fn b() {}\n");
    let lines: Vec<String> = diags.iter().map(ClippyDiag::to_json_line).collect();
    let fixture = env.write_clippy_fixture(&lines);
    (env, fixture)
}

fn setup_mixed_findings_repo() -> (TestEnv, PathBuf) {
    let err_diag = ClippyDiag {
        level: "warning",
        rule: "unwrap_used",
        file: "src/lib.rs",
        line: 1,
        message: "used unwrap in prod",
    };
    let warn_diag = ClippyDiag {
        level: "warning",
        rule: "print_stdout",
        file: "src/lib.rs",
        line: 1,
        message: "print_stdout used in prod",
    };
    setup_edited_repo_with_diags(&[err_diag, warn_diag])
}

fn list_log_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("log"))
        .collect()
}

fn setup_warning_only_repo() -> (TestEnv, PathBuf) {
    let warn_diag = ClippyDiag {
        level: "warning",
        rule: "print_stdout",
        file: "src/lib.rs",
        line: 1,
        message: "print_stdout used in prod",
    };
    setup_edited_repo_with_diags(&[warn_diag])
}

fn write_log_with_age_days(dir: &Path, name: &str, age_days: u64) -> PathBuf {
    let path = write_text(&dir.join(name), "old warning\n");
    let mtime = std::time::SystemTime::now() - std::time::Duration::from_secs(age_days * 86_400);
    let file = fs::File::open(&path).expect("open log file");
    file.set_modified(mtime).expect("set log modified time");
    path
}

#[test]
fn prints_summary_and_grouped_errors_to_stdout_and_writes_warning_log() {
    let (env, fixture) = setup_mixed_findings_repo();
    let output = run_check_with_fixture(&env, &["check"], &fixture);
    let out = stdout_str(&output);
    let logs = list_log_files(&env.repo.join("target/check-it-warnings"));
    assert_eq!(output.status.code(), Some(1), "{}", stderr_str(&output));
    assert_eq!(stderr_str(&output), "");
    assert_mixed_stdout_and_log(&out, &logs);
}

fn assert_mixed_stdout_and_log(out: &str, logs: &[PathBuf]) {
    let summary = "check-it: 1 files — 1 error(s), 1 warning(s)";
    let error_line = ":1 ERROR [unwrap_used] used unwrap in prod";
    assert!(out.contains(summary) && out.contains(error_line), "{out}");
    assert!(!out.contains("WARNING [print_stdout]"), "{out}");
    assert!(out.contains("warnings: print_stdout(1) -> "), "{out}");
    assert_eq!(logs.len(), 1, "expected 1 warning log, got {logs:?}");
    let log_text = fs::read_to_string(&logs[0]).expect("read log");
    assert!(log_text.contains("print_stdout"));
}

#[test]
fn prunes_warning_logs_older_than_seven_days_on_every_run() {
    let env = TestEnv::new();
    env.init_git_repo();
    let log_dir = env.repo.join("target/check-it-warnings");
    let stale = write_log_with_age_days(&log_dir, "stale.log", 8);
    let fresh = write_log_with_age_days(&log_dir, "fresh.log", 1);

    let output = env.command().args(["check"]).output().expect("run check");

    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        stderr_str(&output)
    );
    assert!(!stale.exists(), "stale log should be pruned");
    assert!(fresh.exists(), "fresh log should be kept");
}

#[test]
fn strict_mode_prints_warnings_to_stdout_exits_one_and_writes_no_log() {
    let (env, fixture) = setup_warning_only_repo();
    let output = run_check_with_fixture(&env, &["check", "--strict"], &fixture);
    let out = stdout_str(&output);
    let logs = list_log_files(&env.repo.join("target/check-it-warnings"));

    assert_eq!(
        output.status.code(),
        Some(1),
        "stderr: {}",
        stderr_str(&output)
    );
    assert_eq!(stderr_str(&output), "");
    assert!(
        out.contains(":1 WARNING [print_stdout] print_stdout used in prod"),
        "{out}"
    );
    assert!(!out.contains("warnings:"), "{out}");
    assert!(logs.is_empty(), "strict mode must not write warning logs");
}

#[test]
fn respects_cargo_target_dir_and_falls_back_to_git_dir_for_logs() {
    let (env, fixture) = setup_warning_only_repo();
    let custom_target = env.temp_dir.join("custom-target");
    let with_override = env
        .command()
        .args(["check"])
        .env("CARGO_TARGET_DIR", &custom_target)
        .env("STUB_CLIPPY_JSON_FILE", &fixture)
        .output()
        .expect("run with CARGO_TARGET_DIR");
    assert_eq!(with_override.status.code(), Some(0));
    let override_logs = list_log_files(&custom_target.join("check-it-warnings"));
    assert_eq!(override_logs.len(), 1);

    fs::remove_file(env.repo.join("Cargo.toml")).expect("remove Cargo.toml");
    let fallback = run_check_with_fixture(&env, &["check"], &fixture);
    assert_eq!(fallback.status.code(), Some(0));
    let git_logs = list_log_files(&env.git_dir().join("check-it-warnings"));
    assert_eq!(git_logs.len(), 1);
}

#[test]
fn config_conflict_and_invalid_since_write_only_to_stderr_and_exit_two() {
    let env = TestEnv::new();
    env.init_git_repo();
    env.write_config_at(env.repo.join(".check-it.yaml"), "schema_version: 1\n");
    env.write_config_at(env.repo.join(".check-it.json"), "{\"schema_version\":1}");
    let conflict = env.command().args(["check"]).output().expect("conflict");
    assert_eq!(conflict.status.code(), Some(2));
    assert_eq!(stdout_str(&conflict), "");
    let conflict_err = stderr_str(&conflict);
    assert!(conflict_err.contains(".check-it.yaml"));
    assert!(conflict_err.contains(".check-it.json"));

    fs::remove_file(env.repo.join(".check-it.json")).expect("remove json");
    let bad_args = ["check", "--since", "no-such-rev-xyz"];
    let bad_rev = env.command().args(bad_args).output().expect("bad rev");
    assert_eq!(bad_rev.status.code(), Some(2));
    assert_eq!(stdout_str(&bad_rev), "");
    assert!(stderr_str(&bad_rev).contains("no-such-rev-xyz"));
}

fn write_four_layer_configs(env: &TestEnv, marker: &Path) {
    let global = format!(
        "schema_version: 1\nsteps:\n  probe:\n    kind: custom\n    argv: [\"sh\", \"-c\", \"printf '%s' \\\"$LAYER_SRC\\\" > '{m}'\"]\n    requires: [\"sh\"]\n    env:\n      LAYER_SRC: global\nflows:\n  probe:\n    diff_scoped: false\n    serial: [\"probe\"]\n",
        m = marker.display()
    );
    env.write_config_at(env.config_dir.join("config.yaml"), &global);
    let project = "schema_version: 1\nsteps:\n  probe:\n    env:\n      LAYER_SRC: project\n";
    env.write_config_at(env.repo.join(".check-it.yaml"), project);
    let git_dir_cfg = "schema_version: 1\nsteps:\n  probe:\n    env:\n      LAYER_SRC: git-dir\n";
    env.write_config_at(env.git_dir().join("check-it.yaml"), git_dir_cfg);
    let local = "schema_version: 1\nsteps:\n  probe:\n    env:\n      LAYER_SRC: local\n";
    env.write_config_at(env.repo.join(".check-it.local.yaml"), local);
}

#[test]
fn four_layer_worktree_override_leaves_git_status_clean() {
    let env = TestEnv::new();
    env.init_git_repo();
    let marker = env.temp_dir.join("layer-winner.txt");
    write_four_layer_configs(&env, &marker);
    write_text(
        &env.git_dir().join("info/exclude"),
        ".check-it.local.yaml\n",
    );
    env.git(&["add", ".check-it.yaml"]);
    env.git(&["commit", "-m", "chore: add project config"]);

    let output = env
        .command()
        .args(["run", "probe"])
        .output()
        .expect("probe");
    assert_eq!(output.status.code(), Some(0), "{}", stderr_str(&output));
    assert_eq!(fs::read_to_string(&marker).expect("read marker"), "local");
    assert_eq!(env.git(&["status", "--porcelain"]), "");
}

#[test]
fn warning_log_write_failure_writes_to_stderr_and_exits_two() {
    let (env, fixture) = setup_warning_only_repo();
    let blocker = write_text(&env.temp_dir.join("log-blocker"), "not a directory\n");

    let output = env
        .command()
        .args(["check"])
        .env("CARGO_TARGET_DIR", &blocker)
        .env("STUB_CLIPPY_JSON_FILE", &fixture)
        .output()
        .expect("run with blocked log dir");

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout_str(&output), "");
    assert!(
        stderr_str(&output)
            .to_ascii_lowercase()
            .contains("warning log")
    );
}

#[test]
fn json_mode_emits_schema_v1_for_no_changes() {
    let env = TestEnv::new();
    env.init_git_repo();

    let output = env
        .command()
        .args(["check", "--json"])
        .output()
        .expect("run check --json");

    assert_eq!(output.status.code(), Some(0), "{}", stderr_str(&output));
    assert_eq!(stderr_str(&output), "");
    let json: serde_json::Value = serde_json::from_str(&stdout_str(&output)).expect("valid json");
    assert_eq!(json["schema_version"], 1);
    assert_eq!(json["checked_files"], 0);
    assert_eq!(json["error_count"], 0);
    assert_eq!(json["warning_count"], 0);
    assert_eq!(json["strict"], false);
    assert_eq!(json["exit_code"], 0);
    assert!(json["warning_log_path"].is_null());
    assert_eq!(json["findings"], serde_json::json!([]));
    assert_eq!(json["warning_summary"], serde_json::json!([]));
    assert_eq!(json["environment_errors"], serde_json::json!([]));
}

#[test]
fn json_mode_includes_all_errors_and_warnings_deterministically() {
    let (env, fixture) = setup_mixed_findings_repo();

    let output = run_check_with_fixture(&env, &["check", "--json"], &fixture);

    assert_eq!(output.status.code(), Some(1), "{}", stderr_str(&output));
    assert_eq!(stderr_str(&output), "");
    let json: serde_json::Value = serde_json::from_str(&stdout_str(&output)).expect("valid json");
    assert_eq!(json["schema_version"], 1);
    assert_eq!(json["checked_files"], 1);
    assert_eq!(json["error_count"], 1);
    assert_eq!(json["warning_count"], 1);
    assert_eq!(json["strict"], false);
    assert_eq!(json["exit_code"], 1);
    assert!(json["warning_log_path"].is_string());

    let findings = json["findings"].as_array().expect("findings array");
    assert_eq!(findings.len(), 2);
    assert_eq!(findings[0]["severity"], "error");
    assert_eq!(findings[0]["kind"], "rule");
    assert_eq!(findings[0]["rule"], "unwrap_used");
    assert_eq!(findings[0]["file"], "src/lib.rs");
    assert_eq!(findings[0]["line"], 1);
    assert!(findings[0]["end_line"].is_null());

    assert_eq!(findings[1]["severity"], "warning");
    assert_eq!(findings[1]["kind"], "rule");
    assert_eq!(findings[1]["rule"], "print_stdout");
    assert_eq!(
        json["warning_summary"],
        serde_json::json!([{ "rule": "print_stdout", "count": 1 }])
    );
    assert_eq!(json["environment_errors"], serde_json::json!([]));
}

#[test]
fn json_mode_strict_sets_strict_flag_and_null_warning_log() {
    let (env, fixture) = setup_warning_only_repo();

    let output = run_check_with_fixture(&env, &["check", "--json", "--strict"], &fixture);

    assert_eq!(output.status.code(), Some(1), "{}", stderr_str(&output));
    assert_eq!(stderr_str(&output), "");
    let json: serde_json::Value = serde_json::from_str(&stdout_str(&output)).expect("valid json");
    assert_eq!(json["schema_version"], 1);
    assert_eq!(json["strict"], true);
    assert_eq!(json["exit_code"], 1);
    assert_eq!(json["error_count"], 0);
    assert_eq!(json["warning_count"], 1);
    assert!(json["warning_log_path"].is_null());
    let findings = json["findings"].as_array().expect("findings array");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0]["severity"], "warning");
    assert_eq!(findings[0]["rule"], "print_stdout");
}

#[test]
fn json_mode_invalid_flag_writes_stderr_and_exits_two() {
    let env = TestEnv::new();

    let output = env
        .command()
        .args(["check", "--json", "--no-such-flag"])
        .output()
        .expect("run invalid flag");

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout_str(&output), "");
    assert!(stderr_str(&output).contains("--no-such-flag"));
}
