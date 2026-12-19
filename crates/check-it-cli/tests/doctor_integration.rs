use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_check-it");
const CS_JAR: &str = "checkstyle-14.4.0-all.jar";

const CURL_STUB: &str = r#"#!/bin/sh
out=""
prev=""
for arg in "$@"; do
  if [ "$prev" = "-o" ]; then
    out="$arg"
  fi
  prev="$arg"
done
if [ -n "$out" ]; then
  printf '%s' "${STUB_CURL_BODY:-corrupt-bytes}" > "$out"
fi
exit "${STUB_CURL_EXIT:-0}"
"#;

struct DoctorEnv {
    _root: TempDir,
    repo: PathBuf,
    config_dir: PathBuf,
    data_dir: PathBuf,
    temp_dir: PathBuf,
    home_dir: PathBuf,
    stub_bin: PathBuf,
}

impl DoctorEnv {
    fn new() -> Self {
        let root = TempDir::new().expect("create temp root");
        Self {
            repo: make_dir(root.path().join("repo")),
            config_dir: make_dir(root.path().join("config")),
            data_dir: make_dir(root.path().join("data")),
            temp_dir: make_dir(root.path().join("temp")),
            home_dir: make_dir(root.path().join("home")),
            stub_bin: make_dir(root.path().join("bin")),
            _root: root,
        }
    }

    fn write_repo_file(&self, rel: &str, content: &str) -> PathBuf {
        write_text(&self.repo.join(rel), content)
    }

    fn install_stub(&self, name: &str, body: &str) {
        write_executable(&self.stub_bin.join(name), body);
    }

    fn install_rust_stubs_without_curl(&self) {
        for tool in ["cargo", "rustfmt", "cargo-clippy", "cargo-mutants", "git"] {
            self.install_stub(tool, "#!/bin/sh\nexit 0\n");
        }
    }

    fn command(&self, isolated_path: bool) -> Command {
        let mut cmd = Command::new(BIN);
        let path_val = if isolated_path {
            self.stub_bin.display().to_string()
        } else {
            let parent = std::env::var("PATH").unwrap_or_default();
            format!("{}:{parent}", self.stub_bin.display())
        };
        cmd.args(["--config-dir"])
            .arg(&self.config_dir)
            .args(["--cwd"])
            .arg(&self.repo)
            .env("PATH", path_val)
            .env("HOME", &self.home_dir)
            .env("USERPROFILE", &self.home_dir)
            .env("CHECK_IT_DATA_DIR", &self.data_dir)
            .env("CHECK_IT_TEMP_DIR", &self.temp_dir)
            .env_remove("CHECKSTYLE_JAR")
            .env_remove("GOOGLE_JAVA_FORMAT_JAR")
            .env_remove("ERROR_PRONE_CORE_JAR")
            .env_remove("DATAFLOW_ERRORPRONE_JAR")
            .env_remove("PITEST_JUNIT5_JAR");
        cmd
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

fn assert_no_part_files(dir: &Path) {
    if !dir.is_dir() {
        return;
    }
    for entry in fs::read_dir(dir).expect("read data dir") {
        let name = entry.expect("dir entry").file_name();
        assert!(
            !name.to_string_lossy().ends_with(".part"),
            "leftover part file: {name:?}"
        );
    }
}

#[test]
fn doctor_reports_missing_tools_and_jars_with_exit_two() {
    let env = DoctorEnv::new();
    let cfg = "schema_version: 1\nsteps:\n  missing_step:\n    kind: custom\n    argv: [\"definitely-missing-doctor-tool-xyz\"]\n    requires: [\"definitely-missing-doctor-tool-xyz\"]\n";
    env.write_repo_file(".check-it.yaml", cfg);

    let output = env
        .command(true)
        .args(["doctor", "--all"])
        .output()
        .expect("run doctor --all");

    let out = stdout_str(&output);
    let err = stderr_str(&output);
    assert_eq!(output.status.code(), Some(2));
    assert!(out.contains("definitely-missing-doctor-tool-xyz"), "{out}");
    assert!(out.contains(CS_JAR), "{out}");
    assert!(err.contains("definitely-missing-doctor-tool-xyz"), "{err}");
    assert!(err.contains(CS_JAR), "{err}");
}

#[test]
fn doctor_install_downloads_verifies_sha256_and_exits_zero() {
    let env = DoctorEnv::new();
    env.install_rust_stubs_without_curl();
    env.write_repo_file(
        "Cargo.toml",
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    );

    let output = env
        .command(true)
        .args(["doctor", "--install"])
        .output()
        .expect("run doctor --install");

    assert_eq!(output.status.code(), Some(0), "{}", stderr_str(&output));
    assert_eq!(stderr_str(&output), "");
    assert!(stdout_str(&output).contains("cargo"), "{}", stdout_str(&output));
}

#[test]
fn doctor_install_rejects_bad_checksum_and_cleans_part_file() {
    let env = DoctorEnv::new();
    env.write_repo_file("pom.xml", "<project/>\n");
    env.install_stub("curl", CURL_STUB);
    env.install_stub("java", "#!/bin/sh\nexit 0\n");
    env.install_stub("javac", "#!/bin/sh\nexit 0\n");
    env.install_stub("mvn", "#!/bin/sh\nexit 0\n");

    let output = env
        .command(true)
        .args(["doctor", "--install"])
        .env("STUB_CURL_BODY", "tampered-jar-bytes")
        .output()
        .expect("run doctor --install with bad checksum");

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr_str(&output).contains("checksum mismatch"), "{}", stderr_str(&output));
    assert!(!env.data_dir.join(CS_JAR).exists());
    assert_no_part_files(&env.data_dir);
}
