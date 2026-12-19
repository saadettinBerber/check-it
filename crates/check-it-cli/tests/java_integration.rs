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
        self.write_repo_file(".gitignore", "target/\n");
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

fn ready_maven_env() -> JavaTestEnv {
    let env = JavaTestEnv::new();
    env.install_jars();
    env.init_maven_repo();
    env.write_repo_file("target/classpath.txt", "libs/a.jar");
    env
}

fn assert_no_check_calls(calls: &str) {
    assert!(
        !calls.contains("checkstyle") && !calls.contains("law-of-demeter"),
        "unexpected check calls: {calls}"
    );
}

#[test]
fn format_flag_recomputes_diff_scope_before_checking() {
    let env = ready_maven_env();
    let fmt = BASE_JAVA.replace("int b = 2;", "int b = 42;");
    let fmt_file = env.write_fixture("fmt.java", &fmt);
    env.write_repo_file(JAVA_REL, &BASE_JAVA.replace("int a = 1;", "int a = 99;"));
    let cs = format!("[ERROR] {JAVA_REL}:4: old [alphaErr]\n[ERROR] {JAVA_REL}:7: new [betaErr]\n");
    let cs_out = env.write_fixture("cs.txt", &cs);
    let output = run_format_check(&env, &fmt_file, &cs_out);
    let out = stdout_str(&output);
    assert_eq!(output.status.code(), Some(1), "{}", stderr_str(&output));
    assert!(
        out.contains("betaErr") && !out.contains("alphaErr"),
        "{out}"
    );
    let err = stderr_str(&output);
    let calls = env.calls();
    assert!(err.is_empty(), "unexpected stderr: {err}");
    assert!(calls.contains("--replace"), "missing --replace in: {calls}");
}

fn run_format_check(env: &JavaTestEnv, fmt_file: &Path, cs_out: &Path) -> Output {
    env.command()
        .args(["check", "--format"])
        .env("STUB_FMT_REPLACE_FILE", fmt_file)
        .env("STUB_CS_OUT_FILE", cs_out)
        .env("STUB_CS_EXIT", "1")
        .output()
        .expect("run --format")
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

fn edit_alpha_method(env: &JavaTestEnv) {
    env.write_repo_file(JAVA_REL, &BASE_JAVA.replace("int a = 1;", "int a = 9;"));
}

fn edit_beta_method(env: &JavaTestEnv) {
    env.write_repo_file(JAVA_REL, &BASE_JAVA.replace("int b = 2;", "int b = 9;"));
}

fn run_shadowing_and_lod(env: &JavaTestEnv) -> Output {
    let cs = format!(
        "[ERROR] {JAVA_REL}:4: too many statements [statementCountError]\n\
         [WARN] {JAVA_REL}:4: too long [methodLengthWarning]\n\
         [WARN] {JAVA_REL}:5: naming hint [styleHint]\n"
    );
    let lod = format!("{JAVA_REL}:4  OrderService  alpha  Violation: chained a().b().c()\n");
    let cs_out = env.write_fixture("cs-shadow.txt", &cs);
    let lod_out = env.write_fixture("lod.txt", &lod);
    env.command()
        .args(["check"])
        .env("STUB_CS_OUT_FILE", &cs_out)
        .env("STUB_CS_EXIT", "1")
        .env("STUB_LOD_OUT_FILE", &lod_out)
        .env("STUB_LOD_EXIT", "1")
        .output()
        .expect("run shadowing and lod check")
}

#[test]
fn runs_java_check_flow_with_shadowing_and_lod_findings() {
    let env = ready_maven_env();
    edit_alpha_method(&env);
    let output = run_shadowing_and_lod(&env);
    let out = stdout_str(&output);
    let logs = list_log_files(&env.repo.join("target/check-it-warnings"));
    assert_eq!(output.status.code(), Some(1), "{}", stderr_str(&output));
    assert_eq!(stderr_str(&output), "");
    assert!(out.contains("1 files — 2 error(s), 1 warning(s)"), "{out}");
    assert!(out.contains("statementCountError") && out.contains("law-of-demeter"));
    assert!(!out.contains("methodLengthWarning") && !out.contains("[styleHint]"));
    assert_eq!(logs.len(), 1, "expected 1 warning log: {logs:?}");
    let log_text = fs::read_to_string(&logs[0]).expect("read warning log");
    assert!(log_text.contains("styleHint") && !log_text.contains("methodLengthWarning"));
}

fn run_with_cs_warning(env: &JavaTestEnv, args: &[&str]) -> Output {
    let cs_out = env.write_fixture(
        "cs-warn.txt",
        &format!("[WARN] {JAVA_REL}:4: style hint [styleWarn]\n"),
    );
    env.command()
        .args(args)
        .env("STUB_CS_OUT_FILE", &cs_out)
        .output()
        .expect("run warning check")
}

#[test]
fn java_check_warnings_only_exits_zero_and_strict_prints_without_log() {
    let env = ready_maven_env();
    edit_alpha_method(&env);
    let log_dir = env.repo.join("target/check-it-warnings");
    let strict = run_with_cs_warning(&env, &["check", "--strict"]);
    let strict_out = stdout_str(&strict);
    assert_eq!(strict.status.code(), Some(1), "{}", stderr_str(&strict));
    assert!(strict_out.contains("WARNING [styleWarn]") && !strict_out.contains("warnings:"));
    assert!(list_log_files(&log_dir).is_empty());

    let default = run_with_cs_warning(&env, &["check"]);
    assert_eq!(default.status.code(), Some(0), "{}", stderr_str(&default));
    assert!(stdout_str(&default).contains("warnings: styleWarn(1) -> "));
    assert_eq!(list_log_files(&log_dir).len(), 1);
}

fn run_capturing_xml(env: &JavaTestEnv, args: &[&str], xml_out: &Path) -> Output {
    env.command()
        .args(args)
        .env("STUB_CS_CAPTURE_XML", xml_out)
        .output()
        .expect("run check capturing xml")
}

fn assert_xml_max_body(xml_path: &Path, limit: &str) {
    let xml = fs::read_to_string(xml_path).expect("read captured checkstyle xml");
    let expected_attr = format!(r#"value="{limit}""#);
    let expected_msg = format!("more than {limit} statements");
    assert!(
        xml.contains(&expected_attr) && xml.contains(&expected_msg),
        "{xml}"
    );
}

#[test]
fn passes_max_body_and_class_flags_to_java_checks() {
    let env = ready_maven_env();
    edit_beta_method(&env);
    let xml = env.temp_dir.join("captured-checkstyle.xml");
    let scoped = run_capturing_xml(&env, &["check", "--max-body", "12"], &xml);
    assert_eq!(scoped.status.code(), Some(0), "{}", stderr_str(&scoped));
    assert_xml_max_body(&xml, "12");
    assert!(env.calls().contains("--only com.example.OrderService#beta"));
    assert!(!env.calls().contains("OrderService#alpha"));

    fs::remove_file(&env.call_log).expect("clear call log");
    let whole = run_capturing_xml(&env, &["check", "--class", "--max-body", "9"], &xml);
    assert_eq!(whole.status.code(), Some(0), "{}", stderr_str(&whole));
    assert_xml_max_body(&xml, "9");
    let expected_lod = "law-of-demeter --only com.example.OrderService\n";
    assert!(env.calls().contains(expected_lod), "{}", env.calls());
}

#[test]
fn missing_java_jar_writes_stderr_and_exits_two() {
    let env = JavaTestEnv::new();
    env.init_maven_repo();
    edit_alpha_method(&env);

    let output = env.command().args(["check"]).output().expect("run check");

    let err = stderr_str(&output);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout_str(&output), "");
    assert!(err.contains(FMT_JAR) || err.contains(CS_JAR), "{err}");
}

#[test]
fn java_check_without_format_leaves_git_status_clean() {
    let env = ready_maven_env();
    edit_alpha_method(&env);
    env.git(&["add", JAVA_REL]);
    env.git(&["commit", "-m", "feat: update alpha"]);
    let bad_fmt = env.write_fixture("bad.java", &BASE_JAVA.replace("int a = 1;", "int a=9;"));
    let output = env
        .command()
        .args(["check", "--since", "HEAD~1"])
        .env("STUB_FMT_STDOUT_FILE", &bad_fmt)
        .output()
        .expect("run check without --format");
    assert_eq!(output.status.code(), Some(1), "{}", stderr_str(&output));
    assert!(stdout_str(&output).contains("check-it --format"));
    assert_eq!(stderr_str(&output), "");
    assert!(!env.calls().contains("--replace"));
    assert_eq!(env.git(&["status", "--porcelain"]), "");
}

#[test]
fn format_failure_exits_two_without_running_checks() {
    let env = ready_maven_env();
    env.write_repo_file(JAVA_REL, &BASE_JAVA.replace("int a = 1;", "int a = 2;"));
    let output = env
        .command()
        .args(["check", "--format"])
        .env("STUB_FMT_FAIL_EXIT", "2")
        .env("STUB_FMT_FAIL_MSG", "formatter crashed")
        .output()
        .expect("run failing --format");
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout_str(&output), "");
    assert!(stderr_str(&output).contains("formatter crashed"));
    assert_no_check_calls(&env.calls());
}

#[test]
fn format_leaving_no_diff_returns_clean_no_changes() {
    let env = ready_maven_env();
    env.write_repo_file(JAVA_REL, &BASE_JAVA.replace("int a = 1;", "int a =   1;"));
    let restored = env.write_fixture("restored.java", BASE_JAVA);
    let output = env
        .command()
        .args(["check", "--format"])
        .env("STUB_FMT_REPLACE_FILE", &restored)
        .output()
        .expect("run --format restoring HEAD");
    assert_eq!(output.status.code(), Some(0), "{}", stderr_str(&output));
    assert_eq!(stderr_str(&output), "");
    assert!(stdout_str(&output).contains("no changed files"));
    assert_no_check_calls(&env.calls());
}
