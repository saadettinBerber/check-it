//! Cross-platform path normalization and Windows extended-length prefix stripping.

use std::path::{Component, Path, PathBuf};

const WINDOWS_EXTENDED_UNC_PREFIX: &str = r"\\?\UNC\";
const WINDOWS_EXTENDED_PREFIX: &str = r"\\?\";

/// Normalizes a relative or display path using forward slashes without touching disk.
pub fn normalize_relative_path(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let (prefix, remainder) = split_root_prefix(raw);
    let collapsed = collapse_dot_segments(&remainder);
    assemble_normalized(prefix, &collapsed)
}

/// Resolves `.` and `..` components lexically without accessing the filesystem.
pub fn normalize_lexical(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        push_lexical_component(&mut normalized, component);
    }
    finalize_lexical(path, normalized)
}

/// Canonicalizes an existing path (stripping Windows `\\?\`), falling back to lexical normalization.
pub fn canonicalize_or_lexical(path: &Path) -> PathBuf {
    match std::fs::canonicalize(path) {
        Ok(canonical) => strip_windows_extended_path(&canonical),
        Err(_) => normalize_lexical(path),
    }
}

enum WindowsExtendedPrefix<'a> {
    Unc(&'a str),
    Standard(&'a str),
}

fn strip_windows_extended_prefix(text: &str) -> Option<WindowsExtendedPrefix<'_>> {
    if let Some(rest) = text.strip_prefix(WINDOWS_EXTENDED_UNC_PREFIX) {
        return Some(WindowsExtendedPrefix::Unc(rest));
    }
    text.strip_prefix(WINDOWS_EXTENDED_PREFIX)
        .map(WindowsExtendedPrefix::Standard)
}

fn split_root_prefix(raw: &str) -> (&'static str, String) {
    match strip_windows_extended_prefix(raw) {
        Some(WindowsExtendedPrefix::Unc(rest)) => ("//", rest.replace('\\', "/")),
        Some(WindowsExtendedPrefix::Standard(rest)) => ("", rest.replace('\\', "/")),
        None => split_slash_prefix(raw.replace('\\', "/")),
    }
}

fn split_slash_prefix(slashed: String) -> (&'static str, String) {
    if let Some(rest) = slashed.strip_prefix("//") {
        return ("//", rest.trim_start_matches('/').to_owned());
    }
    if let Some(rest) = slashed.strip_prefix('/') {
        return ("/", rest.to_owned());
    }
    ("", slashed)
}

fn collapse_dot_segments(path: &str) -> String {
    path.split('/')
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .collect::<Vec<_>>()
        .join("/")
}

fn assemble_normalized(prefix: &str, collapsed: &str) -> String {
    if prefix.is_empty() && collapsed.is_empty() {
        return ".".to_owned();
    }
    format!("{prefix}{collapsed}")
}

fn push_lexical_component(out: &mut PathBuf, component: Component<'_>) {
    match component {
        Component::Prefix(prefix) => out.push(prefix.as_os_str()),
        Component::RootDir => out.push(component.as_os_str()),
        Component::CurDir => {}
        Component::ParentDir => push_parent_component(out),
        Component::Normal(segment) => out.push(segment),
    }
}

fn push_parent_component(out: &mut PathBuf) {
    match out.components().next_back() {
        Some(Component::Normal(_)) => {
            out.pop();
        }
        Some(Component::RootDir | Component::Prefix(_)) => {}
        Some(Component::ParentDir | Component::CurDir) | None => {
            out.push(Component::ParentDir.as_os_str());
        }
    }
}

fn finalize_lexical(original: &Path, normalized: PathBuf) -> PathBuf {
    if normalized.as_os_str().is_empty() && !original.as_os_str().is_empty() {
        return PathBuf::from(".");
    }
    normalized
}

fn strip_windows_extended_path(path: &Path) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path.to_path_buf();
    };
    match strip_windows_extended_prefix(text) {
        Some(WindowsExtendedPrefix::Unc(rest)) => PathBuf::from(format!(r"\\{rest}")),
        Some(WindowsExtendedPrefix::Standard(rest)) => PathBuf::from(rest),
        None => path.to_path_buf(),
    }
}
