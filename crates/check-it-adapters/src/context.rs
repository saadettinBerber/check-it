//! Shared adapter context, error types, and path/message helpers.

use std::path::{Path, PathBuf};

use check_it_core::{CoreError, StepSpec, ToolOutcome};
use check_it_platform::{CommandOutput, CommandSpec, normalize_relative_path};

/// Filesystem roots supplied to adapters without relying on process globals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterContext {
    pub workspace_root: PathBuf,
    pub target_dir: Option<PathBuf>,
    pub git_dir: Option<PathBuf>,
    pub temp_dir: PathBuf,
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

pub(crate) fn apply_step_env(mut spec: CommandSpec, step: &StepSpec) -> CommandSpec {
    for (key, value) in &step.env {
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
        fs::metadata(path).expect("metadata").modified().expect("mtime")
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

    #[test]
    fn resolves_tool_jar_from_env_then_data_dir_then_legacy_dir() {
        let tmp = TempDir::new().expect("tempdir");
        let env_jar = tmp.path().join("env/tool.jar");
        let data_dir = tmp.path().join("data");
        let legacy_dir = tmp.path().join("legacy");
        let data_jar = data_dir.join("tool.jar");
        let legacy_jar = legacy_dir.join("tool.jar");
        create_file(&legacy_jar, b"legacy");
        let empty = BTreeMap::new();
        let env = BTreeMap::from([("TOOL_JAR".to_owned(), env_jar.to_string_lossy().into_owned())]);
        let lookup = |step_env: &BTreeMap<String, String>| JarLookup {
            step_env,
            env_key: "TOOL_JAR",
            jar_name: "tool.jar",
            data_dir: &data_dir,
            legacy_dir: Some(&legacy_dir),
        };
        assert_eq!(resolve_tool_jar(&lookup(&empty)), Some(legacy_jar));
        create_file(&data_jar, b"data");
        assert_eq!(resolve_tool_jar(&lookup(&empty)), Some(data_jar.clone()));
        assert_eq!(resolve_tool_jar(&lookup(&env)), Some(data_jar));
        create_file(&env_jar, b"env");
        assert_eq!(resolve_tool_jar(&lookup(&env)), Some(env_jar));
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
