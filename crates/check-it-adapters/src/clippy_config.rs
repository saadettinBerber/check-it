//! Idempotent, atomic merging of embedded defaults with project `clippy.toml`.

use std::fs;
use std::path::{Path, PathBuf};

use crate::context::{AdapterContext, AdapterError, io_error, write_file_idempotent_atomic};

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
    let conf_dir = resolve_clippy_conf_dir(ctx);
    write_file_idempotent_atomic(&conf_dir, CLIPPY_TOML, rendered.as_bytes())?;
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
