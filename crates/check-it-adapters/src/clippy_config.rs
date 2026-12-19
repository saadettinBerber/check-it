//! Idempotent, atomic merging of embedded defaults with project `clippy.toml`.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::context::{AdapterContext, AdapterError};

const CHECK_IT_SUBDIR: &str = "check-it";
const CLIPPY_TOML: &str = "clippy.toml";
const HIDDEN_CLIPPY_TOML: &str = ".clippy.toml";

/// Embedded Clippy thresholds matching the shared Rust coding rules.
pub const EMBEDDED_CLIPPY_TOML: &str = "\
too-many-lines-threshold = 4
too-many-arguments-threshold = 3
max-fn-params-bools = 0
allow-unwrap-in-tests = true
allow-expect-in-tests = true
allow-panic-in-tests = true
allow-print-in-tests = true
allow-dbg-in-tests = true
";

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Picks the preferred `check-it` config directory following the fallback chain.
pub fn resolve_clippy_conf_dir(ctx: &AdapterContext) -> PathBuf {
    if let Some(dir) = ctx.target_dir.as_deref().filter(|path| path.is_dir()) {
        return dir.join(CHECK_IT_SUBDIR);
    }
    if let Some(dir) = ctx.git_dir.as_deref().filter(|path| path.is_dir()) {
        return dir.join(CHECK_IT_SUBDIR);
    }
    ctx.temp_dir.join(CHECK_IT_SUBDIR)
}

/// Merges embedded defaults with an optional project `clippy.toml` and writes atomically.
pub fn write_merged_clippy_toml(ctx: &AdapterContext) -> Result<PathBuf, AdapterError> {
    let rendered = render_merged_toml(&ctx.workspace_root)?;
    let conf_dir = ensure_conf_dir(ctx)?;
    let dest = conf_dir.join(CLIPPY_TOML);
    if matches_existing_bytes(&dest, rendered.as_bytes()) {
        return Ok(conf_dir);
    }
    write_atomic(&conf_dir, &dest, rendered.as_bytes())?;
    Ok(conf_dir)
}

fn render_merged_toml(workspace_root: &Path) -> Result<String, AdapterError> {
    let mut merged = read_project_table(workspace_root)?;
    let defaults: toml::Table = toml::from_str(EMBEDDED_CLIPPY_TOML)?;
    for (key, value) in defaults {
        merged.insert(key, value);
    }
    Ok(toml::to_string(&merged)?)
}

fn read_project_table(workspace_root: &Path) -> Result<toml::Table, AdapterError> {
    let Some(path) = find_project_clippy_toml(workspace_root) else {
        return Ok(toml::Table::new());
    };
    let content = fs::read_to_string(&path).map_err(|source| io_error(&path, source))?;
    Ok(toml::from_str(&content)?)
}

fn find_project_clippy_toml(workspace_root: &Path) -> Option<PathBuf> {
    [CLIPPY_TOML, HIDDEN_CLIPPY_TOML]
        .into_iter()
        .map(|name| workspace_root.join(name))
        .find(|path| path.is_file())
}

fn ensure_conf_dir(ctx: &AdapterContext) -> Result<PathBuf, AdapterError> {
    let dir = resolve_clippy_conf_dir(ctx);
    fs::create_dir_all(&dir).map_err(|source| io_error(&dir, source))?;
    Ok(dir)
}

fn matches_existing_bytes(path: &Path, expected: &[u8]) -> bool {
    fs::read(path).ok().as_deref() == Some(expected)
}

fn write_atomic(dir: &Path, dest: &Path, bytes: &[u8]) -> Result<(), AdapterError> {
    let temp = dir.join(next_temp_name());
    let mut guard = TempFileGuard::new(&temp);
    write_temp_file(&temp, bytes)?;
    fs::rename(&temp, dest).map_err(|source| io_error(dest, source))?;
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

struct TempFileGuard<'a> {
    path: &'a Path,
    active: bool,
}

impl<'a> TempFileGuard<'a> {
    fn new(path: &'a Path) -> Self {
        Self { path, active: true }
    }

    fn disarm(&mut self) {
        self.active = false;
    }
}

impl Drop for TempFileGuard<'_> {
    fn drop(&mut self) {
        if self.active && fs::remove_file(self.path).is_err() {
            // Preserve the primary write or rename error over cleanup failure.
        }
    }
}

fn next_temp_name() -> String {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{CLIPPY_TOML}.{}.{seq}.tmp", std::process::id())
}

fn io_error(path: &Path, source: std::io::Error) -> AdapterError {
    AdapterError::Io {
        path: path.to_path_buf(),
        source,
    }
}
