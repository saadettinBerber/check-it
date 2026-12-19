//! PATH augmentation and cross-platform executable discovery.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::TargetOs;

const WINDOWS_TOOL_EXTENSIONS: &[&str] = &["exe", "cmd", "bat"];
const MACOS_EXTRA_BIN_DIRS: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin"];

/// Finds `name` across the default search directories for the current OS.
pub fn find_executable(name: &str) -> Option<PathBuf> {
    let os = TargetOs::current();
    find_executable_in_dirs(name, &default_search_dirs(os), os)
}

/// Finds `name` in `dirs`, probing Windows script/binary extensions for bare names.
pub fn find_executable_in_dirs(name: &str, dirs: &[PathBuf], os: TargetOs) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    let candidates = candidate_names(name, os);
    dirs.iter()
        .find_map(|dir| find_in_dir(dir, &candidates, os))
}

/// Returns `PATH` entries followed by standard toolchain directories for `os`.
pub fn default_search_dirs(os: TargetOs) -> Vec<PathBuf> {
    let mut dirs = path_env_dirs();
    extend_home_bin_dirs(&mut dirs, os);
    if os == TargetOs::MacOs {
        dirs.extend(MACOS_EXTRA_BIN_DIRS.iter().map(PathBuf::from));
    }
    dirs
}

/// Deduplicates `dirs` preserving first-seen order and joins them as a `PATH` value.
pub fn augmented_path_env(dirs: &[PathBuf]) -> Option<OsString> {
    let unique = deduplicate_non_empty(dirs);
    if unique.is_empty() {
        return None;
    }
    std::env::join_paths(unique).ok()
}

fn path_env_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|raw| std::env::split_paths(&raw).collect())
        .unwrap_or_default()
}

fn extend_home_bin_dirs(dirs: &mut Vec<PathBuf>, os: TargetOs) {
    let Some(home) = dirs::home_dir() else {
        return;
    };
    dirs.push(home.join(".cargo").join("bin"));
    if matches!(os, TargetOs::MacOs | TargetOs::Linux) {
        dirs.push(home.join(".local").join("bin"));
    }
}

fn deduplicate_non_empty(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    dirs.iter()
        .filter(|dir| !dir.as_os_str().is_empty())
        .filter(|dir| seen.insert((*dir).clone()))
        .cloned()
        .collect()
}

fn candidate_names(name: &str, os: TargetOs) -> Vec<String> {
    let mut names = vec![name.to_owned()];
    if os == TargetOs::Windows && Path::new(name).extension().is_none() {
        names.extend(
            WINDOWS_TOOL_EXTENSIONS
                .iter()
                .map(|ext| format!("{name}.{ext}")),
        );
    }
    names
}

fn find_in_dir(dir: &Path, candidates: &[String], os: TargetOs) -> Option<PathBuf> {
    candidates
        .iter()
        .map(|candidate| dir.join(candidate))
        .find(|path| is_executable_for_os(path, os))
}

fn is_executable_for_os(path: &Path, os: TargetOs) -> bool {
    if !path.is_file() {
        return false;
    }
    if os == TargetOs::Windows {
        return true;
    }
    has_unix_exec_bit(path)
}

#[cfg(unix)]
fn has_unix_exec_bit(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    std::fs::metadata(path)
        .map(|meta| meta.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn has_unix_exec_bit(_path: &Path) -> bool {
    true
}
