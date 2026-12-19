mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use check_it_adapters::doctor::{
    DoctorRequest, JarHealth, JarStore, install_managed_jar, run_doctor, verify_managed_jar,
};
use check_it_adapters::tool_catalog::{MANAGED_JARS, ManagedJar};
use check_it_platform::{CommandSpec, PlatformError};
use tempfile::TempDir;

use common::{RecordingRunner, args_of, command_output};

const VALID_BYTES: &[u8] = b"abc";
const VALID_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

const TEST_JAR: ManagedJar = ManagedJar {
    name: "sample",
    file_name: "sample-1.0.0.jar",
    env_key: "SAMPLE_JAR",
    url: "https://example.invalid/sample-1.0.0.jar",
    sha256: VALID_SHA256,
};

struct Dirs {
    _tmp: TempDir,
    data: PathBuf,
    legacy: PathBuf,
    env_file: PathBuf,
    empty_env: BTreeMap<String, String>,
    override_env: BTreeMap<String, String>,
}

impl Dirs {
    fn new() -> Self {
        let tmp = TempDir::new().expect("tempdir");
        let env_file = tmp.path().join("override/sample.jar");
        let override_env = BTreeMap::from([(
            TEST_JAR.env_key.to_owned(),
            env_file.to_string_lossy().into_owned(),
        )]);
        Self {
            data: tmp.path().join("data"),
            legacy: tmp.path().join("legacy"),
            env_file,
            empty_env: BTreeMap::new(),
            override_env,
            _tmp: tmp,
        }
    }

    fn store(&self) -> JarStore<'_> {
        JarStore {
            data_dir: &self.data,
            legacy_dir: Some(&self.legacy),
            step_env: &self.empty_env,
        }
    }

    fn override_store(&self) -> JarStore<'_> {
        JarStore {
            data_dir: &self.data,
            legacy_dir: Some(&self.legacy),
            step_env: &self.override_env,
        }
    }
}

fn write_bytes(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, bytes).expect("write file");
}

fn curl_writing(payload: &'static [u8]) -> RecordingRunner {
    RecordingRunner::with_fn(move |spec| {
        fs::write(output_arg(spec), payload).expect("write downloaded part");
        Ok(command_output(0, "", ""))
    })
}

fn output_arg(spec: &CommandSpec) -> PathBuf {
    let args = args_of(spec);
    let idx = args.iter().position(|a| a == "-o").expect("-o flag");
    PathBuf::from(&args[idx + 1])
}

fn assert_no_part_files(dir: &Path) {
    if !dir.is_dir() {
        return;
    }
    for entry in fs::read_dir(dir).expect("read_dir") {
        let name = entry.expect("entry").file_name();
        assert!(
            !name.to_string_lossy().ends_with(".part"),
            "leftover: {name:?}"
        );
    }
}

fn base_request(dirs: &Dirs, jars: Vec<ManagedJar>) -> DoctorRequest {
    DoctorRequest {
        data_dir: dirs.data.clone(),
        legacy_dir: Some(dirs.legacy.clone()),
        step_env: BTreeMap::new(),
        required_tools: vec!["java".to_owned()],
        managed_jars: jars,
        install: false,
        check_all: false,
    }
}

fn find_only(present: &'static [&'static str]) -> impl Fn(&str) -> Option<PathBuf> {
    move |name| {
        present
            .contains(&name)
            .then(|| PathBuf::from(format!("/bin/{name}")))
    }
}

#[test]
fn verifies_managed_jar_in_env_data_dir_legacy_dir_missing_and_mismatch() {
    let dirs = Dirs::new();
    let legacy_jar = dirs.legacy.join(TEST_JAR.file_name);
    let data_jar = dirs.data.join(TEST_JAR.file_name);
    assert_eq!(
        verify_managed_jar(&TEST_JAR, &dirs.store()),
        JarHealth::Missing
    );
    write_bytes(&legacy_jar, VALID_BYTES);
    assert_eq!(
        verify_managed_jar(&TEST_JAR, &dirs.store()),
        JarHealth::PresentLegacy { path: legacy_jar }
    );
    assert_data_and_override_states(&dirs, &data_jar);
}

fn assert_data_and_override_states(dirs: &Dirs, data_jar: &Path) {
    write_bytes(data_jar, b"bad");
    let bad = verify_managed_jar(&TEST_JAR, &dirs.store());
    assert!(matches!(bad, JarHealth::ChecksumMismatch { ref path, .. } if path == data_jar));
    write_bytes(data_jar, VALID_BYTES);
    let expected = JarHealth::PresentData {
        path: data_jar.to_path_buf(),
    };
    assert_eq!(verify_managed_jar(&TEST_JAR, &dirs.store()), expected);
    assert_override_states(dirs);
}

fn assert_override_states(dirs: &Dirs) {
    let invalid = verify_managed_jar(&TEST_JAR, &dirs.override_store());
    assert!(
        matches!(invalid, JarHealth::EnvOverrideInvalid { ref path, .. } if path == &dirs.env_file)
    );
    write_bytes(&dirs.env_file, VALID_BYTES);
    let valid = JarHealth::EnvOverrideValid {
        path: dirs.env_file.clone(),
    };
    assert_eq!(verify_managed_jar(&TEST_JAR, &dirs.override_store()), valid);
}

#[test]
fn skips_download_when_managed_jar_already_valid() {
    let dirs = Dirs::new();
    let runner = RecordingRunner::returning(command_output(0, "", ""));
    write_bytes(&dirs.legacy.join(TEST_JAR.file_name), VALID_BYTES);
    let legacy = install_managed_jar(&TEST_JAR, &dirs.store(), &runner).expect("legacy");
    assert!(matches!(legacy, JarHealth::PresentLegacy { .. }));
    write_bytes(&dirs.data.join(TEST_JAR.file_name), VALID_BYTES);
    let data = install_managed_jar(&TEST_JAR, &dirs.store(), &runner).expect("data");
    assert!(matches!(data, JarHealth::PresentData { .. }));
    write_bytes(&dirs.env_file, VALID_BYTES);
    let env_ok = install_managed_jar(&TEST_JAR, &dirs.override_store(), &runner).expect("env");
    assert!(matches!(env_ok, JarHealth::EnvOverrideValid { .. }));
    assert!(runner.calls().is_empty());
}

#[test]
fn downloads_verifies_and_atomically_renames_missing_or_corrupt_jar() {
    let dirs = Dirs::new();
    let runner = curl_writing(VALID_BYTES);
    let dest = dirs.data.join(TEST_JAR.file_name);
    let first = install_managed_jar(&TEST_JAR, &dirs.store(), &runner).expect("install");
    assert_eq!(first, JarHealth::PresentData { path: dest.clone() });
    assert_eq!(fs::read(&dest).expect("read"), VALID_BYTES);
    write_bytes(&dest, b"corrupt");
    let second = install_managed_jar(&TEST_JAR, &dirs.store(), &runner).expect("repair");
    assert_eq!(second, JarHealth::PresentData { path: dest.clone() });
    assert_eq!(fs::read(&dest).expect("read repaired"), VALID_BYTES);
    assert_no_part_files(&dirs.data);
    assert_eq!(runner.calls().len(), 2);
    assert_curl_flags(&runner.calls()[0], &dirs.data);
}

fn assert_curl_flags(spec: &CommandSpec, data_dir: &Path) {
    assert_eq!(spec.program, "curl");
    let args = args_of(spec);
    assert_eq!(
        &args[..5],
        &["-fsSL", "--proto", "=https", "--tlsv1.2", "-o"]
    );
    let part = PathBuf::from(&args[5]);
    assert_eq!(part.parent(), Some(data_dir));
    assert!(part.to_string_lossy().ends_with(".part"));
    assert_eq!(args[6], TEST_JAR.url);
}

#[test]
fn removes_part_file_and_errors_on_checksum_mismatch_or_curl_failure() {
    let dirs = Dirs::new();
    let bad_hash = curl_writing(b"tampered");
    let err = install_managed_jar(&TEST_JAR, &dirs.store(), &bad_hash).expect_err("hash err");
    assert!(err.contains("checksum mismatch"), "got: {err}");
    assert!(!dirs.data.join(TEST_JAR.file_name).exists());
    assert_no_part_files(&dirs.data);
    assert_curl_failure_cases(&dirs);
}

fn assert_curl_failure_cases(dirs: &Dirs) {
    let curl_err = RecordingRunner::returning(command_output(22, "", "404 Not Found"));
    let err = install_managed_jar(&TEST_JAR, &dirs.store(), &curl_err).expect_err("curl err");
    assert!(err.contains("404 Not Found"), "got: {err}");
    assert_no_part_files(&dirs.data);
    let spawn_err = RecordingRunner::failing(|| PlatformError::SpawnNotFound {
        program: "curl".to_owned(),
    });
    let err2 = install_managed_jar(&TEST_JAR, &dirs.store(), &spawn_err).expect_err("spawn err");
    assert!(err2.contains("curl"), "got: {err2}");
    assert_no_part_files(&dirs.data);
}

#[test]
fn rejects_corrupt_env_override_without_silent_data_dir_install() {
    let dirs = Dirs::new();
    write_bytes(&dirs.env_file, b"corrupt-override");
    let runner = curl_writing(VALID_BYTES);
    let err =
        install_managed_jar(&TEST_JAR, &dirs.override_store(), &runner).expect_err("override err");
    assert!(err.contains(TEST_JAR.env_key), "got: {err}");
    assert!(runner.calls().is_empty());
    assert!(!dirs.data.join(TEST_JAR.file_name).exists());
}

#[test]
fn doctor_reports_healthy_only_when_required_tools_and_jars_pass() {
    let dirs = Dirs::new();
    let runner = RecordingRunner::returning(command_output(0, "", ""));
    let req = base_request(&dirs, vec![TEST_JAR]);
    let missing = run_doctor(&req, &runner, find_only(&[]));
    assert!(!missing.is_healthy());
    assert!(!missing.curl_missing);
    assert!(missing.error_summary().iter().any(|m| m.contains("java")));
    assert!(
        missing
            .error_summary()
            .iter()
            .any(|m| m.contains(TEST_JAR.file_name))
    );
    assert_healthy_without_curl(&dirs, &req, &runner);
}

fn assert_healthy_without_curl(dirs: &Dirs, req: &DoctorRequest, runner: &RecordingRunner) {
    write_bytes(&dirs.data.join(TEST_JAR.file_name), VALID_BYTES);
    let healthy = run_doctor(req, runner, find_only(&["java"]));
    assert!(healthy.is_healthy());
    assert!(!healthy.curl_missing);
    assert!(healthy.error_summary().is_empty());
}

#[test]
fn doctor_install_requires_curl_when_jar_is_missing() {
    let dirs = Dirs::new();
    let mut req = base_request(&dirs, vec![TEST_JAR]);
    req.install = true;
    let no_curl = run_doctor(&req, &curl_writing(VALID_BYTES), find_only(&["java"]));
    assert!(!no_curl.is_healthy());
    assert!(no_curl.curl_missing);
    assert!(no_curl.error_summary().iter().any(|m| m.contains("curl")));
}

#[test]
fn doctor_install_repairs_missing_jar_with_curl() {
    let dirs = Dirs::new();
    let mut req = base_request(&dirs, vec![TEST_JAR]);
    req.install = true;
    let repaired = run_doctor(
        &req,
        &curl_writing(VALID_BYTES),
        find_only(&["java", "curl"]),
    );
    assert!(repaired.is_healthy());
    assert!(repaired.jars[0].installed);
}

#[test]
fn doctor_all_mode_checks_entire_catalog() {
    let dirs = Dirs::new();
    let mut req = base_request(&dirs, Vec::new());
    req.check_all = true;
    let runner = RecordingRunner::returning(command_output(0, "", ""));
    let report = run_doctor(&req, &runner, find_only(&["java"]));
    assert_eq!(report.jars.len(), MANAGED_JARS.len());
    assert!(!report.curl_missing);
    assert!(!report.is_healthy());
}
