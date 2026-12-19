use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_check-it");
const JAVA_REL: &str = "src/main/java/com/example/OrderService.java";
const CS_JAR: &str = "checkstyle-14.4.0-all.jar";
const FMT_JAR: &str = "google-java-format-2.0.0-all-deps.jar";

const BASE_JAVA: &str = "\
package com.example;
public class OrderService {
    public void alpha() {
        int a = 1;
    }
    public void beta() {
        int b = 2;
    }
}
";

const SAMPLE_AST: &str = "\
COMPILATION_UNIT -> COMPILATION_UNIT [1:0]
|--PACKAGE_DEF -> package [1:0]
|--CLASS_DEF -> CLASS_DEF [2:0]
|   |--IDENT -> OrderService [2:13]
|   `--OBJBLOCK -> OBJBLOCK [2:26]
|       |--METHOD_DEF -> METHOD_DEF [3:4]
|       |   |--IDENT -> alpha [3:16]
|       |   `--SLIST -> { [3:24]
|       |       `--RCURLY -> } [5:4]
|       `--METHOD_DEF -> METHOD_DEF [6:4]
|           |--IDENT -> beta [6:16]
|           `--SLIST -> { [6:23]
|               `--RCURLY -> } [8:4]
";

const JAVA_STUB: &str = r#"#!/bin/sh
if [ -n "${STUB_CALL_LOG:-}" ]; then
  printf 'java %s\n' "$*" >> "$STUB_CALL_LOG"
fi
has_ast=0
has_replace=0
has_cs_cfg=0
is_fmt=0
is_cs=0
prev=""
last=""
for arg in "$@"; do
  case "$arg" in
    -t) has_ast=1 ;;
    --replace) has_replace=1 ;;
    -c) has_cs_cfg=1 ;;
    *google-java-format*) is_fmt=1 ;;
    *checkstyle*) is_cs=1 ;;
  esac
  if [ "$prev" = "-c" ] && [ -n "${STUB_CS_CAPTURE_XML:-}" ]; then
    cp "$arg" "$STUB_CS_CAPTURE_XML"
  fi
  prev="$arg"
  last="$arg"
done
if [ "$has_ast" -eq 1 ]; then
  if [ -n "${STUB_AST_FILE:-}" ] && [ -f "$STUB_AST_FILE" ]; then
    cat "$STUB_AST_FILE"
  fi
  exit 0
fi
if [ "$is_fmt" -eq 1 ]; then
  if [ "$has_replace" -eq 1 ]; then
    if [ -n "${STUB_FMT_FAIL_EXIT:-}" ]; then
      printf '%s\n' "${STUB_FMT_FAIL_MSG:-format failed}" >&2
      exit "$STUB_FMT_FAIL_EXIT"
    fi
    if [ -n "${STUB_FMT_REPLACE_FILE:-}" ] && [ -f "$STUB_FMT_REPLACE_FILE" ]; then
      cp "$STUB_FMT_REPLACE_FILE" "$last"
    fi
    exit 0
  fi
  if [ -n "${STUB_FMT_STDOUT_FILE:-}" ] && [ -f "$STUB_FMT_STDOUT_FILE" ]; then
    cat "$STUB_FMT_STDOUT_FILE"
  else
    cat "$last"
  fi
  exit 0
fi
if [ "$is_cs" -eq 1 ] && [ "$has_cs_cfg" -eq 1 ]; then
  if [ -n "${STUB_CS_OUT_FILE:-}" ] && [ -f "$STUB_CS_OUT_FILE" ]; then
    cat "$STUB_CS_OUT_FILE"
  fi
  exit "${STUB_CS_EXIT:-0}"
fi
exit 0
"#;

const LOD_STUB: &str = r#"#!/bin/sh
if [ -n "${STUB_CALL_LOG:-}" ]; then
  printf 'law-of-demeter %s\n' "$*" >> "$STUB_CALL_LOG"
fi
if [ -n "${STUB_LOD_OUT_FILE:-}" ] && [ -f "$STUB_LOD_OUT_FILE" ]; then
  cat "$STUB_LOD_OUT_FILE"
fi
exit "${STUB_LOD_EXIT:-0}"
"#;

const MVN_STUB: &str = r#"#!/bin/sh
if [ -n "${STUB_CALL_LOG:-}" ]; then
  printf 'mvn %s\n' "$*" >> "$STUB_CALL_LOG"
fi
mkdir -p target
printf 'libs/a.jar' > target/classpath.txt
exit 0
"#;

struct JavaTestEnv {
    _root: TempDir,
    repo: PathBuf,
    config_dir: PathBuf,
    data_dir: PathBuf,
    temp_dir: PathBuf,
    home_dir: PathBuf,
    stub_bin: PathBuf,
    call_log: PathBuf,
    ast_file: PathBuf,
}

impl JavaTestEnv {
    fn new() -> Self {
        let root = TempDir::new().expect("create temp root");
        let temp_dir = make_dir(root.path().join("temp"));
        let env = Self {
            repo: make_dir(root.path().join("repo")),
            config_dir: make_dir(root.path().join("config")),
            data_dir: make_dir(root.path().join("data")),
            home_dir: make_dir(root.path().join("home")),
            stub_bin: make_dir(root.path().join("bin")),
            call_log: temp_dir.join("calls.log"),
            ast_file: temp_dir.join("ast.txt"),
            temp_dir,
            _root: root,
        };
        env.install_stubs();
        write_text(&env.ast_file, SAMPLE_AST);
        env
    }

    fn install_stubs(&self) {
        write_executable(&self.stub_bin.join("java"), JAVA_STUB);
        write_executable(&self.stub_bin.join("law-of-demeter"), LOD_STUB);
        write_executable(&self.stub_bin.join("mvn"), MVN_STUB);
    }

    fn install_jars(&self) {
        write_text(&self.data_dir.join(CS_JAR), "stub-cs");
        write_text(&self.data_dir.join(FMT_JAR), "stub-fmt");
    }

    fn init_maven_repo(&self) {
        self.git(&["init"]);
        self.git(&["config", "user.email", "test@example.com"]);
        self.git(&["config", "user.name", "Test User"]);
        self.write_repo_file("pom.xml", "<project/>\n");
        self.write_repo_file(JAVA_REL, BASE_JAVA);
        self.git(&["add", "."]);
        self.git(&["commit", "-m", "chore: init maven repo"]);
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
            .env("STUB_AST_FILE", &self.ast_file)
            .env_remove("CARGO_TARGET_DIR")
            .env_remove("CHECKSTYLE_JAR")
            .env_remove("GOOGLE_JAVA_FORMAT_JAR");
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

#[test]
fn format_flag_recomputes_diff_scope_before_checking() {
    let env = JavaTestEnv::new();
    env.install_jars();
    env.init_maven_repo();
    env.write_repo_file("target/classpath.txt", "libs/a.jar");
    let alpha_dirty = BASE_JAVA.replace("int a = 1;", "int a = 99;");
    let beta_formatted = BASE_JAVA.replace("int b = 2;", "int b = 42;");
    env.write_repo_file(JAVA_REL, &alpha_dirty);
    let replace_file = env.write_fixture("formatted.java", &beta_formatted);
    let cs_out = env.write_fixture(
        "cs.txt",
        &format!(
            "[ERROR] {JAVA_REL}:4: old alpha issue [alphaErr]\n[ERROR] {JAVA_REL}:7: new beta issue [betaErr]\n"
        ),
    );

    let output = env
        .command()
        .args(["check", "--format"])
        .env("STUB_FMT_REPLACE_FILE", &replace_file)
        .env("STUB_CS_OUT_FILE", &cs_out)
        .env("STUB_CS_EXIT", "1")
        .output()
        .expect("run --format");

    let out = stdout_str(&output);
    assert_eq!(output.status.code(), Some(1), "stderr: {}", stderr_str(&output));
    assert!(out.contains("betaErr") && !out.contains("alphaErr"), "{out}");
    assert_eq!(stderr_str(&output), "");
    assert!(env.calls().contains("--replace"), "calls: {}", env.calls());
}

#[test]
fn format_failure_exits_two_without_running_checks() {
    let env = JavaTestEnv::new();
    env.install_jars();
    env.init_maven_repo();
    env.write_repo_file(JAVA_REL, &BASE_JAVA.replace("int a = 1;", "int a = 2;"));

    let output = env
        .command()
        .args(["check", "--format"])
        .env("STUB_FMT_FAIL_EXIT", "2")
        .env("STUB_FMT_FAIL_MSG", "formatter crashed")
        .output()
        .expect("run failing --format");

    let calls = env.calls();
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout_str(&output), "");
    assert!(stderr_str(&output).contains("formatter crashed"));
    assert!(!calls.contains("checkstyle") && !calls.contains("law-of-demeter"), "{calls}");
}

#[test]
fn format_leaving_no_diff_returns_clean_no_changes() {
    let env = JavaTestEnv::new();
    env.install_jars();
    env.init_maven_repo();
    env.write_repo_file(JAVA_REL, &BASE_JAVA.replace("int a = 1;", "int a =   1;"));
    let restored = env.write_fixture("restored.java", BASE_JAVA);

    let output = env
        .command()
        .args(["check", "--format"])
        .env("STUB_FMT_REPLACE_FILE", &restored)
        .output()
        .expect("run --format restoring HEAD");

    let calls = env.calls();
    assert_eq!(output.status.code(), Some(0), "stderr: {}", stderr_str(&output));
    assert_eq!(stderr_str(&output), "");
    assert!(stdout_str(&output).contains("no changed files"), "{}", stdout_str(&output));
    assert!(!calls.contains("checkstyle") && !calls.contains("law-of-demeter"), "{calls}");
}
