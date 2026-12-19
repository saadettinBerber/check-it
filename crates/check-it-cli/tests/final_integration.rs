use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_check-it");
const JAVA_REL: &str = "src/main/java/com/example/OrderService.java";
const EP_CORE_JAR: &str = "error_prone_core-2.52.0-with-dependencies.jar";
const EP_DATAFLOW_JAR: &str = "dataflow-errorprone-3.41.0-eisop1.jar";
const PIT_JAR: &str = "pitest-junit5-plugin-1.2.3.jar";

const RUST_CARGO_STUB: &str = r#"#!/bin/sh
if [ -n "${STUB_CALL_LOG:-}" ]; then
  printf 'cargo %s\n' "$*" >> "$STUB_CALL_LOG"
fi
if [ "$1" = "test" ]; then
  exit "${STUB_TEST_EXIT:-0}"
fi
if [ "$1" = "mutants" ]; then
  out_dir=""
  prev=""
  for arg in "$@"; do
    if [ "$prev" = "--output" ]; then
      out_dir="$arg"
    fi
    prev="$arg"
  done
  if [ -n "$out_dir" ] && [ -n "${STUB_MISSED_FILE:-}" ] && [ -f "$STUB_MISSED_FILE" ]; then
    mkdir -p "$out_dir/mutants.out"
    cp "$STUB_MISSED_FILE" "$out_dir/mutants.out/missed.txt"
  fi
  exit "${STUB_MUTANTS_EXIT:-2}"
fi
exit 0
"#;

const MVN_STUB: &str = r#"#!/bin/sh
if [ -n "${STUB_CALL_LOG:-}" ]; then
  printf 'mvn %s\n' "$*" >> "$STUB_CALL_LOG"
fi
mkdir -p target target/pit-reports
printf 'libs/a.jar' > target/classpath.txt
if [ -n "${STUB_PIT_XML_FILE:-}" ] && [ -f "$STUB_PIT_XML_FILE" ]; then
  cp "$STUB_PIT_XML_FILE" target/pit-reports/mutations.xml
fi
exit "${STUB_MVN_EXIT:-0}"
"#;

const JAVAC_STUB: &str = r#"#!/bin/sh
if [ -n "${STUB_CALL_LOG:-}" ]; then
  printf 'javac %s\n' "$*" >> "$STUB_CALL_LOG"
fi
if [ -n "${STUB_JAVAC_ERR_FILE:-}" ] && [ -f "$STUB_JAVAC_ERR_FILE" ]; then
  cat "$STUB_JAVAC_ERR_FILE" >&2
fi
exit "${STUB_JAVAC_EXIT:-0}"
"#;

const PIT_XML: &str = r#"<mutations>
  <mutation detected="false" status="SURVIVED">
    <sourceFile>OrderService.java</sourceFile>
    <mutatedClass>com.example.OrderService</mutatedClass>
    <lineNumber>4</lineNumber>
    <description>replaced return value with 0</description>
  </mutation>
  <mutation detected="false" status="NO_COVERAGE">
    <sourceFile>OrderService.java</sourceFile>
    <mutatedClass>com.example.OrderService</mutatedClass>
    <lineNumber>5</lineNumber>
    <description>removed call to helper</description>
  </mutation>
</mutations>
"#;

struct FinalEnv {
    _root: TempDir,
    repo: PathBuf,
    config_dir: PathBuf,
    data_dir: PathBuf,
    temp_dir: PathBuf,
    home_dir: PathBuf,
    stub_bin: PathBuf,
    call_log: PathBuf,
}

impl FinalEnv {
    fn new() -> Self {
        let root = TempDir::new().expect("create temp root");
        let temp_dir = make_dir(root.path().join("temp"));
        Self {
            repo: make_dir(root.path().join("repo")),
            config_dir: make_dir(root.path().join("config")),
            data_dir: make_dir(root.path().join("data")),
            home_dir: make_dir(root.path().join("home")),
            stub_bin: make_dir(root.path().join("bin")),
            call_log: temp_dir.join("calls.log"),
            temp_dir,
            _root: root,
        }
    }

    fn install_rust_stubs(&self) {
        write_executable(&self.stub_bin.join("cargo"), RUST_CARGO_STUB);
        write_executable(&self.stub_bin.join("cargo-mutants"), "#!/bin/sh\nexit 0\n");
    }

    fn install_java_stubs_and_jars(&self) {
        write_executable(&self.stub_bin.join("mvn"), MVN_STUB);
        write_executable(&self.stub_bin.join("javac"), JAVAC_STUB);
        write_executable(&self.stub_bin.join("java"), "#!/bin/sh\nexit 0\n");
        write_text(&self.data_dir.join(EP_CORE_JAR), "stub-ep-core");
        write_text(&self.data_dir.join(EP_DATAFLOW_JAR), "stub-ep-dataflow");
        write_text(&self.data_dir.join(PIT_JAR), "stub-pit");
    }

    fn init_git_repo(&self) {
        self.git(&["init", "-b", "main"]);
        self.git(&["config", "user.email", "test@example.com"]);
        self.git(&["config", "user.name", "Test User"]);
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

    fn write_repo_file(&self, rel: &str, content: &str) -> PathBuf {
        write_text(&self.repo.join(rel), content)
    }

    fn write_fixture(&self, name: &str, content: &str) -> PathBuf {
        write_text(&self.temp_dir.join(name), content)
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
            .env("HOME", &self.home_dir)
            .env("USERPROFILE", &self.home_dir)
            .env("CHECK_IT_DATA_DIR", &self.data_dir)
            .env("CHECK_IT_TEMP_DIR", &self.temp_dir)
            .env("STUB_CALL_LOG", &self.call_log)
            .env_remove("CARGO_TARGET_DIR")
            .env_remove("ERROR_PRONE_CORE_JAR")
            .env_remove("DATAFLOW_ERRORPRONE_JAR")
            .env_remove("PITEST_JUNIT5_JAR");
        cmd
    }

    fn calls(&self) -> String {
        fs::read_to_string(&self.call_log).unwrap_or_default()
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

fn setup_clean_rust_repo(lib_src: &str) -> FinalEnv {
    let env = FinalEnv::new();
    env.install_rust_stubs();
    env.init_git_repo();
    env.write_repo_file(
        "Cargo.toml",
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    );
    env.write_repo_file("src/lib.rs", lib_src);
    env.git(&["add", "."]);
    env.git(&["commit", "-m", "chore: init"]);
    env
}

fn setup_rust_feature_repo() -> (FinalEnv, PathBuf) {
    let env = setup_clean_rust_repo("pub fn add(a: i32, b: i32) -> i32 { a + b }\n");
    env.git(&["checkout", "-b", "feat/work"]);
    env.write_repo_file(
        "src/lib.rs",
        "pub fn add(a: i32, b: i32) -> i32 { a - b }\n",
    );
    env.git(&["add", "."]);
    env.git(&["commit", "-m", "feat: change add"]);
    let missed = env.write_fixture("missed.txt", "src/lib.rs:1:5: replace add -> i32 with 0\n");
    (env, missed)
}

#[test]
fn final_runs_rust_final_and_logs_surviving_mutants_as_warnings() {
    let (env, missed) = setup_rust_feature_repo();
    let default = env
        .command()
        .args(["final"])
        .env("STUB_MISSED_FILE", &missed)
        .output()
        .expect("run final");
    let out = stdout_str(&default);
    let logs = list_log_files(&env.repo.join("target/check-it-warnings"));
    assert_eq!(default.status.code(), Some(0), "{}", stderr_str(&default));
    assert_eq!(stderr_str(&default), "");
    assert!(out.contains("warnings: cargo-mutants(1) -> "), "{out}");
    assert_eq!(logs.len(), 1);
    assert!(
        fs::read_to_string(&logs[0])
            .expect("read log")
            .contains("cargo-mutants")
    );
}

#[test]
fn final_strict_promotes_surviving_mutants_and_skips_warning_log() {
    let (env, missed) = setup_rust_feature_repo();
    let strict = env
        .command()
        .args(["final", "--strict"])
        .env("STUB_MISSED_FILE", &missed)
        .output()
        .expect("run final --strict");
    assert_eq!(strict.status.code(), Some(1), "{}", stderr_str(&strict));
    assert_eq!(stderr_str(&strict), "");
    assert!(stdout_str(&strict).contains("WARNING [cargo-mutants]"));
    let logs = list_log_files(&env.repo.join("target/check-it-warnings"));
    assert!(logs.is_empty(), "--strict must not write a warning log");
}

fn setup_java_feature_repo() -> FinalEnv {
    let env = FinalEnv::new();
    env.install_java_stubs_and_jars();
    env.init_git_repo();
    env.write_repo_file(".gitignore", "target/\n");
    env.write_repo_file("pom.xml", "<project/>\n");
    env.write_repo_file(
        JAVA_REL,
        "package com.example;\nclass OrderService { int f() { return 1; } }\n",
    );
    env.git(&["add", "."]);
    env.git(&["commit", "-m", "chore: init java"]);
    env.git(&["checkout", "-b", "feat/java-final"]);
    env.write_repo_file(
        JAVA_REL,
        "package com.example;\nclass OrderService { int f() { return 2; } }\n",
    );
    env.git(&["add", "."]);
    env.git(&["commit", "-m", "feat: update service"]);
    env
}

#[test]
fn final_runs_java_final_pit_before_error_prone() {
    let env = setup_java_feature_repo();
    let pit_xml = env.write_fixture("mutations.xml", PIT_XML);
    let ep_err = env.write_fixture(
        "ep.err",
        &format!("{JAVA_REL}:4: error: [NullAway] dereferenced expression may be null\n"),
    );
    let output = env
        .command()
        .args(["final"])
        .env("STUB_PIT_XML_FILE", &pit_xml)
        .env("STUB_JAVAC_ERR_FILE", &ep_err)
        .env("STUB_JAVAC_EXIT", "1")
        .output()
        .expect("run java final");
    assert_eq!(output.status.code(), Some(1), "{}", stderr_str(&output));
    assert_java_final_output_and_order(&env, &output);
}

fn assert_java_final_output_and_order(env: &FinalEnv, output: &Output) {
    let out = stdout_str(output);
    let calls = env.calls();
    let mvn_pos = calls.find("mvn ").expect("mvn call recorded");
    let javac_pos = calls.find("javac ").expect("javac call recorded");
    assert!(
        mvn_pos < javac_pos,
        "expected PIT before Error Prone:\n{calls}"
    );
    assert!(out.contains("ERROR [NullAway]"), "{out}");
    assert!(out.contains("warnings: pit(2) -> "), "{out}");
    assert_eq!(stderr_str(output), "");
}

#[test]
fn final_with_no_changes_or_invalid_base_branch_respects_exit_contract() {
    let env = setup_clean_rust_repo("pub fn ok() {}\n");
    let clean = env
        .command()
        .args(["final"])
        .output()
        .expect("run clean final");
    assert_eq!(clean.status.code(), Some(0), "{}", stderr_str(&clean));
    assert!(stdout_str(&clean).contains("no changed files"));
    assert_eq!(stderr_str(&clean), "");

    let bad = env
        .command()
        .args(["final", "no-such-branch-xyz"])
        .output()
        .expect("run invalid base final");
    assert_eq!(bad.status.code(), Some(2));
    assert_eq!(stdout_str(&bad), "");
    assert!(stderr_str(&bad).contains("no-such-branch-xyz"));
}
