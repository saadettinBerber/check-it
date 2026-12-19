//! Environment diagnostics and managed JAR verification and installation.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use check_it_platform::{CommandRunner, CommandSpec};

use crate::context::concise_failure_message;
use crate::sha256::sha256_file_hex;
use crate::tool_catalog::{MANAGED_JARS, ManagedJar};

static PART_SEQ: AtomicU64 = AtomicU64::new(0);

/// Verification status of a managed external tool JAR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JarHealth {
    EnvOverrideValid {
        path: PathBuf,
    },
    EnvOverrideInvalid {
        path: PathBuf,
        reason: String,
    },
    PresentData {
        path: PathBuf,
    },
    PresentLegacy {
        path: PathBuf,
    },
    Missing,
    ChecksumMismatch {
        path: PathBuf,
        expected: String,
        actual: String,
    },
}

impl JarHealth {
    /// Returns `true` when the JAR is present and matches its pinned SHA-256 digest.
    pub fn is_ok(&self) -> bool {
        matches!(
            self,
            Self::EnvOverrideValid { .. } | Self::PresentData { .. } | Self::PresentLegacy { .. }
        )
    }
}

/// Search directories and environment overrides for locating a managed JAR.
#[derive(Debug, Clone, Copy)]
pub struct JarStore<'a> {
    pub data_dir: &'a Path,
    pub legacy_dir: Option<&'a Path>,
    pub step_env: &'a BTreeMap<String, String>,
}

/// Presence check outcome for a required external executable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCheck {
    pub name: String,
    pub found: Option<PathBuf>,
}

/// Verification and optional installation outcome for a single managed JAR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JarCheck {
    pub jar: ManagedJar,
    pub health: JarHealth,
    pub installed: bool,
    pub error: Option<String>,
}

/// Inputs controlling environment diagnostics and optional JAR installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoctorRequest {
    pub data_dir: PathBuf,
    pub legacy_dir: Option<PathBuf>,
    pub step_env: BTreeMap<String, String>,
    pub required_tools: Vec<String>,
    pub managed_jars: Vec<ManagedJar>,
    pub install: bool,
    pub check_all: bool,
}

impl DoctorRequest {
    fn jar_store(&self) -> JarStore<'_> {
        JarStore {
            data_dir: &self.data_dir,
            legacy_dir: self.legacy_dir.as_deref(),
            step_env: &self.step_env,
        }
    }
}

/// Aggregated result of running tool and managed JAR diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoctorReport {
    pub tools: Vec<ToolCheck>,
    pub jars: Vec<JarCheck>,
    pub curl_missing: bool,
}

impl DoctorReport {
    /// Returns `true` when required tools exist, all JARs are valid, and `curl` is available if needed.
    pub fn is_healthy(&self) -> bool {
        !self.curl_missing
            && self.tools.iter().all(|tool| tool.found.is_some())
            && self
                .jars
                .iter()
                .all(|jar| jar.health.is_ok() && jar.error.is_none())
    }

    /// Formats concise human-readable diagnostics for every failed check.
    pub fn error_summary(&self) -> Vec<String> {
        let mut errors: Vec<String> = self
            .tools
            .iter()
            .filter(|tool| tool.found.is_none())
            .map(|tool| format!("missing required tool: {}", tool.name))
            .collect();
        if self.curl_missing {
            errors.push("missing required tool for JAR download: curl".to_owned());
        }
        errors.extend(self.jars.iter().filter_map(format_jar_error));
        errors
    }
}

/// Checks `step_env`, `data_dir`, and optional `legacy_dir` in priority order with SHA-256 verification.
pub fn verify_managed_jar(jar: &ManagedJar, store: &JarStore<'_>) -> JarHealth {
    if let Some(raw) = non_empty_env(store.step_env, jar.env_key) {
        return verify_env_override(jar, PathBuf::from(raw));
    }
    let data_path = store.data_dir.join(jar.file_name);
    if data_path.is_file() {
        return verify_store_file(jar, data_path, StoreOrigin::Data);
    }
    if let Some(legacy_path) = store.legacy_dir.map(|dir| dir.join(jar.file_name))
        && legacy_path.is_file()
    {
        return verify_store_file(jar, legacy_path, StoreOrigin::Legacy);
    }
    JarHealth::Missing
}

/// Downloads, SHA-256 verifies, and atomically installs `jar` into `data_dir` when missing or corrupt.
pub fn install_managed_jar(
    jar: &ManagedJar,
    store: &JarStore<'_>,
    runner: &dyn CommandRunner,
) -> Result<JarHealth, String> {
    let health = verify_managed_jar(jar, store);
    match health {
        JarHealth::EnvOverrideValid { .. }
        | JarHealth::PresentData { .. }
        | JarHealth::PresentLegacy { .. } => Ok(health),
        JarHealth::EnvOverrideInvalid { path, reason } => {
            Err(override_invalid_message(jar, &path, &reason))
        }
        JarHealth::Missing | JarHealth::ChecksumMismatch { .. } => {
            download_and_install(jar, store.data_dir, runner)
        }
    }
}

/// Runs executable and managed JAR checks, optionally installing missing or corrupt JARs.
pub fn run_doctor(
    request: &DoctorRequest,
    runner: &dyn CommandRunner,
    find_tool: impl Fn(&str) -> Option<PathBuf>,
) -> DoctorReport {
    let tools = check_required_tools(&request.required_tools, &find_tool);
    let verified = verify_all_jars(request);
    let curl_missing =
        request.install && any_needs_download(&verified) && find_tool("curl").is_none();
    let ctx = InstallCtx {
        request,
        runner,
        curl_missing,
    };
    let jars = verified
        .into_iter()
        .map(|(jar, health)| finalize_jar_check(&ctx, jar, health))
        .collect();
    DoctorReport {
        tools,
        jars,
        curl_missing,
    }
}

#[derive(Clone, Copy)]
enum StoreOrigin {
    Data,
    Legacy,
}

struct InstallCtx<'a> {
    request: &'a DoctorRequest,
    runner: &'a dyn CommandRunner,
    curl_missing: bool,
}

fn verify_all_jars(request: &DoctorRequest) -> Vec<(ManagedJar, JarHealth)> {
    let store = request.jar_store();
    select_jars(request)
        .into_iter()
        .map(|jar| {
            let health = verify_managed_jar(&jar, &store);
            (jar, health)
        })
        .collect()
}

fn non_empty_env<'a>(env: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    env.get(key)
        .map(String::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn verify_env_override(jar: &ManagedJar, path: PathBuf) -> JarHealth {
    if !path.is_file() {
        return JarHealth::EnvOverrideInvalid {
            path,
            reason: "file not found".to_owned(),
        };
    }
    match sha256_file_hex(&path) {
        Ok(actual) if actual.eq_ignore_ascii_case(jar.sha256) => {
            JarHealth::EnvOverrideValid { path }
        }
        Ok(actual) => JarHealth::EnvOverrideInvalid {
            path,
            reason: format!("checksum mismatch: expected {}, got {actual}", jar.sha256),
        },
        Err(err) => JarHealth::EnvOverrideInvalid {
            path,
            reason: format!("failed to read file: {err}"),
        },
    }
}

fn verify_store_file(jar: &ManagedJar, path: PathBuf, origin: StoreOrigin) -> JarHealth {
    match sha256_file_hex(&path) {
        Ok(actual) if actual.eq_ignore_ascii_case(jar.sha256) => match origin {
            StoreOrigin::Data => JarHealth::PresentData { path },
            StoreOrigin::Legacy => JarHealth::PresentLegacy { path },
        },
        Ok(actual) => JarHealth::ChecksumMismatch {
            path,
            expected: jar.sha256.to_owned(),
            actual,
        },
        Err(err) => JarHealth::ChecksumMismatch {
            path,
            expected: jar.sha256.to_owned(),
            actual: format!("<read error: {err}>"),
        },
    }
}

fn download_and_install(
    jar: &ManagedJar,
    data_dir: &Path,
    runner: &dyn CommandRunner,
) -> Result<JarHealth, String> {
    fs::create_dir_all(data_dir)
        .map_err(|err| format!("failed to create data dir {}: {err}", data_dir.display()))?;
    let part_path = data_dir.join(next_part_name(jar.file_name));
    let mut guard = PartFileGuard::new(&part_path);
    run_curl_download(jar, &part_path, runner)?;
    verify_downloaded_digest(jar, &part_path)?;
    let dest = data_dir.join(jar.file_name);
    fs::rename(&part_path, &dest).map_err(|err| {
        format!(
            "failed to install {} to {}: {err}",
            jar.file_name,
            dest.display()
        )
    })?;
    guard.disarm();
    Ok(JarHealth::PresentData { path: dest })
}

fn run_curl_download(
    jar: &ManagedJar,
    part_path: &Path,
    runner: &dyn CommandRunner,
) -> Result<(), String> {
    let spec = CommandSpec::new("curl")
        .args(["-fsSL", "--proto", "=https", "--tlsv1.2", "-o"])
        .arg(part_path)
        .arg(jar.url);
    let output = runner
        .run(&spec)
        .map_err(|err| format!("failed to download {}: {err}", jar.file_name))?;
    if output.exit_code == 0 {
        return Ok(());
    }
    let detail = concise_failure_message(&output, format!("exit code {}", output.exit_code));
    Err(format!("curl failed for {}: {detail}", jar.file_name))
}

fn verify_downloaded_digest(jar: &ManagedJar, part_path: &Path) -> Result<(), String> {
    let actual = sha256_file_hex(part_path)
        .map_err(|err| format!("failed to read downloaded {}: {err}", jar.file_name))?;
    if actual.eq_ignore_ascii_case(jar.sha256) {
        return Ok(());
    }
    Err(format!(
        "checksum mismatch for {}: expected {}, got {actual}",
        jar.file_name, jar.sha256
    ))
}

fn check_required_tools(
    required_tools: &[String],
    find_tool: impl Fn(&str) -> Option<PathBuf>,
) -> Vec<ToolCheck> {
    required_tools
        .iter()
        .map(|name| ToolCheck {
            name: name.clone(),
            found: find_tool(name),
        })
        .collect()
}

fn select_jars(request: &DoctorRequest) -> Vec<ManagedJar> {
    if !request.check_all {
        return request.managed_jars.clone();
    }
    let mut jars = MANAGED_JARS.to_vec();
    for jar in &request.managed_jars {
        if !jars
            .iter()
            .any(|existing| existing.file_name == jar.file_name)
        {
            jars.push(*jar);
        }
    }
    jars
}

fn any_needs_download(verified: &[(ManagedJar, JarHealth)]) -> bool {
    verified.iter().any(|(_, health)| {
        matches!(
            health,
            JarHealth::Missing | JarHealth::ChecksumMismatch { .. }
        )
    })
}

fn finalize_jar_check(ctx: &InstallCtx<'_>, jar: ManagedJar, health: JarHealth) -> JarCheck {
    if !ctx.request.install || health.is_ok() {
        return unchanged_jar_check(jar, health, None);
    }
    match &health {
        JarHealth::EnvOverrideInvalid { path, reason } => {
            let msg = override_invalid_message(&jar, path, reason);
            unchanged_jar_check(jar, health, Some(msg))
        }
        JarHealth::Missing | JarHealth::ChecksumMismatch { .. } if ctx.curl_missing => {
            let msg = format!("cannot download {}: curl not found", jar.file_name);
            unchanged_jar_check(jar, health, Some(msg))
        }
        _ => install_or_record_error(ctx, jar, health),
    }
}

fn install_or_record_error(ctx: &InstallCtx<'_>, jar: ManagedJar, health: JarHealth) -> JarCheck {
    match download_and_install(&jar, &ctx.request.data_dir, ctx.runner) {
        Ok(installed_health) => JarCheck {
            jar,
            health: installed_health,
            installed: true,
            error: None,
        },
        Err(err) => unchanged_jar_check(jar, health, Some(err)),
    }
}

fn unchanged_jar_check(jar: ManagedJar, health: JarHealth, error: Option<String>) -> JarCheck {
    JarCheck {
        jar,
        health,
        installed: false,
        error,
    }
}

fn format_jar_error(check: &JarCheck) -> Option<String> {
    if let Some(error) = &check.error {
        return Some(error.clone());
    }
    format_health_error(&check.jar, &check.health)
}

fn format_health_error(jar: &ManagedJar, health: &JarHealth) -> Option<String> {
    match health {
        JarHealth::EnvOverrideInvalid { path, reason } => {
            Some(override_invalid_message(jar, path, reason))
        }
        JarHealth::Missing => Some(format!(
            "missing managed jar: {} ({})",
            jar.name, jar.file_name
        )),
        JarHealth::ChecksumMismatch {
            path,
            expected,
            actual,
        } => Some(format_mismatch(jar.file_name, path, (expected, actual))),
        _ => None,
    }
}

fn format_mismatch(file_name: &str, path: &Path, digests: (&str, &str)) -> String {
    let (expected, actual) = digests;
    format!(
        "checksum mismatch for {file_name} at {}: expected {expected}, got {actual}",
        path.display()
    )
}

fn override_invalid_message(jar: &ManagedJar, path: &Path, reason: &str) -> String {
    format!(
        "{} override invalid at {}: {reason}",
        jar.env_key,
        path.display()
    )
}

fn next_part_name(file_name: &str) -> String {
    let seq = PART_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{file_name}.{}.{seq}.part", std::process::id())
}

struct PartFileGuard<'a> {
    path: &'a Path,
    active: bool,
}

impl<'a> PartFileGuard<'a> {
    fn new(path: &'a Path) -> Self {
        Self { path, active: true }
    }

    fn disarm(&mut self) {
        self.active = false;
    }
}

impl Drop for PartFileGuard<'_> {
    fn drop(&mut self) {
        if self.active && fs::remove_file(self.path).is_err() {
            // Preserve the primary download or verification error over cleanup failure.
        }
    }
}
