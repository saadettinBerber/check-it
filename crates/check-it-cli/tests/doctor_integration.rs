use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use check_it_adapters::tool_catalog::ManagedJar;
use check_it_cli::cli::{CliCommand, CliRequest, DoctorOptions};
use check_it_cli::doctor_cmd::{DoctorRuntime, execute_doctor_with};
use check_it_core::{FormatMode, OutputMode, ScopeMode};
use check_it_platform::{
    CommandOutput, CommandRunner, CommandSpec, PlatformError, SystemCommandRunner,
};
use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_check-it");
const CS_JAR: &str = "checkstyle-14.4.0-all.jar";
const SAMPLE_JAR: ManagedJar = ManagedJar {
    name: "sample-jar",
    file_name: "sample-1.0.0.jar",
    env_key: "SAMPLE_JAR",
    url: "https://example.invalid/sample-1.0.0.jar",
    sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
};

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

struct StubPathRunner {
    stub_bin: PathBuf,
    body: &'static str,
}

impl CommandRunner for StubPathRunner {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, PlatformError> {
        let isolated = spec
            .clone()
            .env("PATH", &self.stub_bin)
            .env("STUB_CURL_BODY", self.body);
        SystemCommandRunner.run(&isolated)
    }
}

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

    fn command(&self) -> Command {
        let mut cmd = Command::new(BIN);
        cmd.args(["--config-dir"])
            .arg(&self.config_dir)
            .args(["--cwd"])
            .arg(&self.repo)
            .env("PATH", &self.stub_bin)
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

    fn request(&self, options: DoctorOptions) -> CliRequest {
        CliRequest {
            command: CliCommand::Doctor(options),
            flow_name: "doctor".to_owned(),
            scope_mode: ScopeMode::ChangedLines,
            since: None,
            base_branch: None,
            output_mode: OutputMode::Default,
            format_mode: FormatMode::CheckOnly,
            max_body: None,
            config_dir: Some(self.config_dir.clone()),
            cwd: Some(self.repo.clone()),
        }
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
            "leftover: {name:?}"
        );
    }
}

#[test]
fn doctor_reports_missing_tools_and_jars_with_exit_two() {
    let env = DoctorEnv::new();
    let cfg = "schema_version: 1\nsteps:\n  missing_step:\n    kind: custom\n    argv: [\"definitely-missing-doctor-tool-xyz\"]\n    requires: [\"definitely-missing-doctor-tool-xyz\"]\n";
    env.write_repo_file(".check-it.yaml", cfg);

    let output = env
        .command()
        .args(["doctor", "--all"])
        .output()
        .expect("doctor --all");

    let out = stdout_str(&output);
    let err = stderr_str(&output);
    assert_eq!(output.status.code(), Some(2));
    assert!(out.contains("definitely-missing-doctor-tool-xyz"), "{out}");
    assert!(out.contains(CS_JAR), "{out}");
    assert!(err.contains("definitely-missing-doctor-tool-xyz"), "{err}");
    assert!(err.contains(CS_JAR), "{err}");
}

fn run_sample_install(env: &DoctorEnv) -> check_it_cli::pipeline::PipelineOutput {
    let runner = StubPathRunner {
        stub_bin: env.stub_bin.clone(),
        body: "abc",
    };
    let options = DoctorOptions {
        install: true,
        check_all: false,
    };
    let runtime = DoctorRuntime {
        data_dir_override: Some(&env.data_dir),
        jars_override: Some(&[SAMPLE_JAR]),
        runner: &runner,
        find_tool: &|name| Some(env.stub_bin.join(name)),
    };
    execute_doctor_with(&env.request(options), options, &runtime).expect("doctor")
}

#[test]
fn doctor_install_downloads_verifies_sha256_and_exits_zero() {
    let env = DoctorEnv::new();
    env.write_repo_file("pom.xml", "<project/>\n");
    env.install_stub("curl", CURL_STUB);
    let output = run_sample_install(&env);
    assert_eq!(output.exit_code, 0, "{}", output.stderr);
    assert_eq!(output.stderr, "");
    assert!(output.stdout.contains("(installed)"), "{}", output.stdout);
    let installed = env.data_dir.join(SAMPLE_JAR.file_name);
    assert_eq!(fs::read(&installed).expect("read jar"), b"abc");
    assert_no_part_files(&env.data_dir);
}

#[test]
fn doctor_install_rejects_bad_checksum_and_cleans_part_file() {
    let env = DoctorEnv::new();
    env.write_repo_file("pom.xml", "<project/>\n");
    env.install_stub("curl", CURL_STUB);
    for tool in ["java", "javac", "mvn"] {
        env.install_stub(tool, "#!/bin/sh\nexit 0\n");
    }
    let output = env
        .command()
        .args(["doctor", "--install"])
        .env("STUB_CURL_BODY", "tampered-jar-bytes")
        .output()
        .expect("run doctor --install with bad checksum");
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr_str(&output).contains("checksum mismatch"),
        "{}",
        stderr_str(&output)
    );
    assert!(!env.data_dir.join(CS_JAR).exists());
    assert_no_part_files(&env.data_dir);
}

#[test]
fn doctor_succeeds_without_curl_in_rust_repo() {
    let env = DoctorEnv::new();
    env.install_rust_stubs_without_curl();
    env.write_repo_file(
        "Cargo.toml",
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    );
    let output = env
        .command()
        .args(["doctor"])
        .output()
        .expect("run rust doctor");
    let out = stdout_str(&output);
    assert_eq!(output.status.code(), Some(0), "{}", stderr_str(&output));
    assert_eq!(stderr_str(&output), "");
    assert!(
        out.contains("OK cargo") && out.contains("(none required)"),
        "{out}"
    );
}

#[test]
fn doctor_reports_config_error_on_stderr_only_exit_two() {
    let env = DoctorEnv::new();
    env.write_repo_file(".check-it.yaml", "schema_version: 1\n");
    env.write_repo_file(".check-it.json", "{\"schema_version\": 1}");
    let output = env
        .command()
        .args(["doctor"])
        .output()
        .expect("run doctor conflict");
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout_str(&output), "");
    let err = stderr_str(&output);
    assert!(
        err.contains(".check-it.yaml") && err.contains(".check-it.json"),
        "{err}"
    );
}
