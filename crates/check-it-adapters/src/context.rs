//! Shared adapter context, error types, and path/message helpers.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use check_it_core::{CoreError, DiffScope, FormatMode, StepSpec, ToolOutcome};
use check_it_platform::{CommandOutput, CommandRunner, CommandSpec, normalize_relative_path};

use crate::tool_catalog::ManagedJar;

const CHECK_IT_SUBDIR: &str = "check-it";
const LEGACY_JAVA_CHECK_DIR: &str = ".local/share/java-check";
static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Filesystem roots and execution options supplied to adapters without process globals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterContext {
    pub workspace_root: PathBuf,
    pub target_dir: Option<PathBuf>,
    pub git_dir: Option<PathBuf>,
    pub temp_dir: PathBuf,
    pub data_dir: PathBuf,
    pub diff_scope: Option<DiffScope>,
    pub diff_base: Option<String>,
    pub format_mode: FormatMode,
    pub max_body: Option<NonZeroUsize>,
}

impl AdapterContext {
    /// Builds a context with default optional fields for the given roots.
    pub fn new(workspace_root: PathBuf, temp_dir: PathBuf, data_dir: PathBuf) -> Self {
        Self {
            workspace_root,
            target_dir: None,
            git_dir: None,
            temp_dir,
            data_dir,
            diff_scope: None,
            diff_base: None,
            format_mode: FormatMode::CheckOnly,
            max_body: None,
        }
    }
}

/// Picks the preferred `check-it` artifact directory (`target_dir`, `git_dir`, then `temp_dir`).
pub fn resolve_check_it_dir(ctx: &AdapterContext) -> PathBuf {
    if let Some(dir) = ctx.target_dir.as_deref().filter(|path| path.is_dir()) {
        return dir.join(CHECK_IT_SUBDIR);
    }
    if let Some(dir) = ctx.git_dir.as_deref().filter(|path| path.is_dir()) {
        return dir.join(CHECK_IT_SUBDIR);
    }
    ctx.temp_dir.join(CHECK_IT_SUBDIR)
}

/// Inputs used to locate an external tool JAR across env, data, and legacy directories.
#[derive(Debug, Clone, Copy)]
pub struct JarLookup<'a> {
    pub step_env: &'a BTreeMap<String, String>,
    pub env_key: &'a str,
    pub jar_name: &'a str,
    pub data_dir: &'a Path,
    pub legacy_dir: Option<&'a Path>,
}

/// Resolves the first existing JAR path from `step_env[env_key]`, `data_dir`, then `legacy_dir`.
pub fn resolve_tool_jar(lookup: &JarLookup<'_>) -> Option<PathBuf> {
    let from_env = non_empty_env(lookup.step_env, lookup.env_key).map(PathBuf::from);
    let from_data = Some(lookup.data_dir.join(lookup.jar_name));
    let from_legacy = lookup.legacy_dir.map(|dir| dir.join(lookup.jar_name));
    [from_env, from_data, from_legacy]
        .into_iter()
        .flatten()
        .find(|path| path.is_file())
}

/// Returns the default legacy `java-check` JAR directory under the user's home directory.
pub fn legacy_java_check_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|home| PathBuf::from(home).join(LEGACY_JAVA_CHECK_DIR))
}

/// Writes `content` to `dir/file_name` atomically, skipping the write when bytes already match.
pub fn write_file_idempotent_atomic(
    dir: &Path,
    file_name: &str,
    content: &[u8],
) -> Result<PathBuf, AdapterError> {
    fs::create_dir_all(dir).map_err(|source| io_error(dir, source))?;
    let dest = dir.join(file_name);
    if matches_existing_bytes(&dest, content) {
        return Ok(dest);
    }
    write_atomic(dir, file_name, content)?;
    Ok(dest)
}

/// Typed errors returned by fallible adapter helpers such as config merging.
#[derive(Debug, thiserror::Error)]
pub enum AdapterError {
    #[error("failed to parse clippy.toml: {0}")]
    InvalidClippyToml(#[from] toml::de::Error),
    #[error("failed to serialize clippy.toml: {0}")]
    SerializeClippyToml(#[from] toml::ser::Error),
    #[error("filesystem error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid finding path {path}: {source}")]
    InvalidPath {
        path: String,
        #[source]
        source: CoreError,
    },
}

pub(crate) fn relative_to_workspace(workspace_root: &Path, raw: &str) -> String {
    let normalized = normalize_relative_path(raw.trim());
    let root = normalize_relative_path(&workspace_root.to_string_lossy());
    strip_workspace_prefix(&normalized, &root)
}

pub(crate) fn non_empty_env<'a>(env: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    env.get(key)
        .map(String::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub(crate) fn resolve_catalog_jar(
    step_env: &BTreeMap<String, String>,
    data_dir: &Path,
    jar: ManagedJar,
) -> Option<PathBuf> {
    let legacy_dir = legacy_java_check_dir();
    let lookup = JarLookup {
        step_env,
        env_key: jar.env_key,
        jar_name: jar.file_name,
        data_dir,
        legacy_dir: legacy_dir.as_deref(),
    };
    resolve_tool_jar(&lookup)
}

pub(crate) fn parse_positive_usize(text: &str) -> Option<usize> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse::<usize>().ok().filter(|value| *value > 0)
}

pub(crate) struct ToolLog<'a> {
    pub tool: &'a str,
    pub dir: &'a Path,
    pub file: &'a str,
}

impl ToolLog<'_> {
    pub(crate) fn run(
        &self,
        spec: &CommandSpec,
        runner: &dyn CommandRunner,
    ) -> Result<CommandOutput, ToolOutcome> {
        runner.run(spec).map_err(|err| {
            let msg = err.to_string();
            self.write(&msg);
            env_error(self.tool, msg)
        })
    }

    pub(crate) fn failure(&self, output: &CommandOutput, fallback: String) -> ToolOutcome {
        self.write(&combined_output(output));
        env_error(self.tool, concise_failure_message(output, fallback))
    }

    fn write(&self, content: &str) {
        if fs::create_dir_all(self.dir).is_ok()
            && fs::write(self.dir.join(self.file), content).is_err()
        {
            // Preserve the primary tool error when diagnostic logging fails.
        }
    }
}

fn combined_output(output: &CommandOutput) -> String {
    match (output.stdout.is_empty(), output.stderr.is_empty()) {
        (true, _) => output.stderr.clone(),
        (_, true) => output.stdout.clone(),
        (false, false) => format!("{}\n{}", output.stdout, output.stderr),
    }
}

pub(crate) fn apply_step_env(spec: CommandSpec, step: &StepSpec) -> CommandSpec {
    apply_env_map(spec, &step.env)
}

pub(crate) fn apply_env_map(mut spec: CommandSpec, env: &BTreeMap<String, String>) -> CommandSpec {
    for (key, value) in env {
        spec = spec.env(key, value);
    }
    spec
}

pub(crate) fn env_error(tool: &str, message: String) -> ToolOutcome {
    ToolOutcome::EnvironmentError {
        tool: tool.to_owned(),
        message,
    }
}

pub(crate) fn concise_failure_message(output: &CommandOutput, fallback: String) -> String {
    first_non_empty_line(&output.stderr)
        .or_else(|| first_non_empty_line(&output.stdout))
        .map(str::to_owned)
        .unwrap_or(fallback)
}

fn strip_workspace_prefix(path: &str, root: &str) -> String {
    if root.is_empty() || root == "." {
        return path.to_owned();
    }
    if root == "/" {
        return path.strip_prefix('/').unwrap_or(path).to_owned();
    }
    let with_slash = format!("{root}/");
    path.strip_prefix(&with_slash).unwrap_or(path).to_owned()
}

fn first_non_empty_line(stream: &str) -> Option<&str> {
    stream.lines().map(str::trim).find(|line| !line.is_empty())
}

fn matches_existing_bytes(path: &Path, expected: &[u8]) -> bool {
    fs::read(path).ok().as_deref() == Some(expected)
}

fn write_atomic(dir: &Path, file_name: &str, bytes: &[u8]) -> Result<(), AdapterError> {
    let dest = dir.join(file_name);
    let temp = dir.join(next_temp_name(file_name));
    let mut guard = TempFileGuard::new(temp);
    write_temp_file(guard.path(), bytes)?;
    fs::rename(guard.path(), &dest).map_err(|source| io_error(&dest, source))?;
    guard.disarm();
    Ok(())
}

fn write_temp_file(path: &Path, bytes: &[u8]) -> Result<(), AdapterError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|source| io_error(path, source))?;
    file.write_all(bytes)
        .map_err(|source| io_error(path, source))
}

pub(crate) struct TempFileGuard {
    path: PathBuf,
    active: bool,
}

impl TempFileGuard {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self { path, active: true }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn disarm(&mut self) {
        self.active = false;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.active && fs::remove_file(&self.path).is_err() {
            // Preserve the primary error over best-effort temporary file cleanup.
        }
    }
}

fn next_temp_name(file_name: &str) -> String {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{file_name}.{}.{seq}.tmp", std::process::id())
}

pub(crate) fn io_error(path: &Path, source: std::io::Error) -> AdapterError {
    AdapterError::Io {
        path: path.to_path_buf(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::Path;
    use std::time::{Duration, SystemTime};

    use tempfile::TempDir;

    use super::{JarLookup, resolve_tool_jar, write_file_idempotent_atomic};

    fn create_file(path: &Path, content: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent dirs");
        }
        fs::write(path, content).expect("write fixture file");
    }

    fn file_mtime(path: &Path) -> SystemTime {
        fs::metadata(path)
            .expect("metadata")
            .modified()
            .expect("mtime")
    }

    fn set_older_mtime(path: &Path) {
        let old = SystemTime::now() - Duration::from_secs(120);
        let file = fs::File::options().write(true).open(path).expect("open");
        file.set_modified(old).expect("set_modified");
    }

    fn assert_no_temp_leftovers(dir: &Path) {
        for entry in fs::read_dir(dir).expect("read_dir") {
            let name = entry.expect("entry").file_name();
            assert!(!name.to_string_lossy().ends_with(".tmp"));
        }
    }

    fn lookup_in<'a>(
        step_env: &'a BTreeMap<String, String>,
        data_dir: &'a Path,
        legacy_dir: &'a Path,
    ) -> Option<std::path::PathBuf> {
        let lookup = JarLookup {
            step_env,
            env_key: "TOOL_JAR",
            jar_name: "tool.jar",
            data_dir,
            legacy_dir: Some(legacy_dir),
        };
        resolve_tool_jar(&lookup)
    }

    #[test]
    fn resolves_tool_jar_from_env_then_data_dir_then_legacy_dir() {
        let tmp = TempDir::new().expect("tempdir");
        let env_jar = tmp.path().join("env/tool.jar");
        let (data_dir, legacy_dir) = (tmp.path().join("data"), tmp.path().join("legacy"));
        let (data_jar, legacy_jar) = (data_dir.join("tool.jar"), legacy_dir.join("tool.jar"));
        create_file(&legacy_jar, b"legacy");
        let empty = BTreeMap::new();
        let env = BTreeMap::from([(
            "TOOL_JAR".to_owned(),
            env_jar.to_string_lossy().into_owned(),
        )]);
        assert_eq!(lookup_in(&empty, &data_dir, &legacy_dir), Some(legacy_jar));
        create_file(&data_jar, b"data");
        assert_eq!(
            lookup_in(&empty, &data_dir, &legacy_dir),
            Some(data_jar.clone())
        );
        assert_eq!(lookup_in(&env, &data_dir, &legacy_dir), Some(data_jar));
        create_file(&env_jar, b"env");
        assert_eq!(lookup_in(&env, &data_dir, &legacy_dir), Some(env_jar));
    }

    #[test]
    fn writes_file_idempotently_and_atomically() {
        let tmp = TempDir::new().expect("tempdir");
        let dir = tmp.path().join("nested");
        let first = write_file_idempotent_atomic(&dir, "rules.xml", b"<rules/>").expect("write");
        assert_eq!(fs::read(&first).expect("read"), b"<rules/>");
        assert_no_temp_leftovers(&dir);
        set_older_mtime(&first);
        let before = file_mtime(&first);
        let second = write_file_idempotent_atomic(&dir, "rules.xml", b"<rules/>").expect("same");
        assert_eq!(second, first);
        assert_eq!(file_mtime(&first), before);
        write_file_idempotent_atomic(&dir, "rules.xml", b"<rules v='2'/>").expect("update");
        assert_eq!(fs::read(&first).expect("read updated"), b"<rules v='2'/>");
        assert_no_temp_leftovers(&dir);
    }
}
