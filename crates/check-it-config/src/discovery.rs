use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use check_it_core::{
    ConfigLayer, DefaultsLayer, FlowGroup, FlowSpec, LayerOrigin, StepKind, StepLayer,
};
use check_it_platform::{PlatformDirs, TargetOs};

use crate::error::ConfigError;
use crate::schema::{ConfigFormat, LayerContext, parse_layer_str};

const SUPPORTED_EXTENSIONS: [&str; 3] = ["yaml", "yml", "json"];
const GLOBAL_STEM: &str = "config";
const PROJECT_STEM: &str = ".check-it";
const GIT_DIR_STEM: &str = "check-it";
const LOCAL_STEM: &str = ".check-it.local";

/// Repository locations used alongside platform directories to discover config layers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoPaths {
    pub project_root: PathBuf,
    pub git_dir: Option<PathBuf>,
    pub worktree_root: Option<PathBuf>,
}

/// Directories searched for the four user-supplied configuration layers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerPaths {
    pub global_dir: PathBuf,
    pub project_root: PathBuf,
    pub git_dir: Option<PathBuf>,
    pub worktree_root: Option<PathBuf>,
}

impl LayerPaths {
    /// Builds layer discovery paths from resolved platform directories and repository paths.
    pub fn from_platform(dirs: &PlatformDirs, repo: RepoPaths) -> Self {
        Self {
            global_dir: dirs.config_dir.clone(),
            project_root: repo.project_root,
            git_dir: repo.git_dir,
            worktree_root: repo.worktree_root,
        }
    }
}

/// Returns the built-in default Rust configuration layer.
pub fn embedded_default_layer() -> ConfigLayer {
    let steps = BTreeMap::from([
        (
            "rustfmt".to_owned(),
            default_builtin_step("rustfmt", &["cargo", "rustfmt"]),
        ),
        (
            "clippy".to_owned(),
            default_builtin_step("clippy", &["cargo", "cargo-clippy"]),
        ),
    ]);
    let flows = BTreeMap::from([("check".to_owned(), default_check_flow())]);
    ConfigLayer {
        origin: LayerOrigin::Embedded,
        steps,
        flows,
        shadow_rules: Vec::new(),
        defaults: DefaultsLayer::default(),
    }
}

/// Loads the embedded default layer followed by discovered global, project, git-dir, and local layers.
pub fn load_layers(paths: &LayerPaths, os: TargetOs) -> Result<Vec<ConfigLayer>, ConfigError> {
    let mut layers = vec![embedded_default_layer()];
    let candidates = layer_slots(paths);
    for slot in candidates {
        if let Some(layer) = load_optional_layer(slot, os)? {
            layers.push(layer);
        }
    }
    Ok(layers)
}

/// Resolves at most one configuration file for `stem` (`yaml`, `yml`, or `json`) in `dir`.
pub fn resolve_layer_file(
    dir: &Path,
    stem: &str,
    layer: LayerOrigin,
) -> Result<Option<PathBuf>, ConfigError> {
    let mut matches: Vec<PathBuf> = SUPPORTED_EXTENSIONS
        .iter()
        .map(|ext| dir.join(format!("{stem}.{ext}")))
        .filter(|path| path.is_file())
        .collect();
    if matches.len() > 1 {
        matches.sort();
        return Err(ConfigError::ConflictingLayerFiles {
            layer,
            files: matches,
        });
    }
    Ok(matches.pop())
}

struct LayerSlot<'a> {
    dir: &'a Path,
    stem: &'a str,
    origin: LayerOrigin,
}

impl<'a> LayerSlot<'a> {
    fn new(dir: &'a Path, stem: &'a str, origin: LayerOrigin) -> Self {
        Self { dir, stem, origin }
    }
}

fn layer_slots(paths: &LayerPaths) -> Vec<LayerSlot<'_>> {
    let mut slots = vec![
        LayerSlot::new(&paths.global_dir, GLOBAL_STEM, LayerOrigin::Global),
        LayerSlot::new(&paths.project_root, PROJECT_STEM, LayerOrigin::Project),
    ];
    if let Some(git_dir) = paths.git_dir.as_deref() {
        slots.push(LayerSlot::new(
            git_dir,
            GIT_DIR_STEM,
            LayerOrigin::WorktreeGitDir,
        ));
    }
    if let Some(worktree_root) = paths.worktree_root.as_deref() {
        slots.push(LayerSlot::new(
            worktree_root,
            LOCAL_STEM,
            LayerOrigin::WorktreeLocal,
        ));
    }
    slots
}

fn load_optional_layer(
    slot: LayerSlot<'_>,
    os: TargetOs,
) -> Result<Option<ConfigLayer>, ConfigError> {
    let Some(path) = resolve_layer_file(slot.dir, slot.stem, slot.origin)? else {
        return Ok(None);
    };
    let format = format_from_path(&path)?;
    let content = std::fs::read_to_string(&path).map_err(|source| ConfigError::ReadFile {
        path: path.clone(),
        source,
    })?;
    let context = LayerContext::new(slot.origin, os);
    parse_layer_str(&content, format, context).map(Some)
}

fn format_from_path(path: &Path) -> Result<ConfigFormat, ConfigError> {
    match path.extension().and_then(|ext| ext.to_str()) {
        Some("yaml" | "yml") => Ok(ConfigFormat::Yaml),
        Some("json") => Ok(ConfigFormat::Json),
        other => Err(ConfigError::InvalidValue {
            field: "config extension".to_owned(),
            value: other.unwrap_or_default().to_owned(),
            reason: "expected yaml, yml, or json".to_owned(),
        }),
    }
}

fn default_builtin_step(tool: &str, requires: &[&str]) -> StepLayer {
    StepLayer {
        kind: Some(StepKind::Builtin {
            tool: tool.to_owned(),
        }),
        requires: Some(requires.iter().map(|item| (*item).to_owned()).collect()),
        ..StepLayer::default()
    }
}

fn default_check_flow() -> FlowSpec {
    FlowSpec {
        groups: vec![FlowGroup::Parallel(vec![
            "rustfmt".to_owned(),
            "clippy".to_owned(),
        ])],
        diff_scoped: true,
    }
}

#[cfg(test)]
mod tests {
    use check_it_core::LayerOrigin;
    use tempfile::TempDir;

    use super::{embedded_default_layer, resolve_layer_file};
    use crate::error::ConfigError;

    #[test]
    fn embedded_clippy_step_requires_cargo_and_cargo_clippy() {
        let layer = embedded_default_layer();
        assert_eq!(
            layer.steps["clippy"].requires,
            Some(vec!["cargo".to_owned(), "cargo-clippy".to_owned()])
        );
    }

    #[test]
    fn rejects_multiple_config_files_in_same_layer() {
        let dir = TempDir::new().expect("temp dir should be created");
        std::fs::write(dir.path().join(".check-it.yaml"), "schema_version: 1\n")
            .expect("write yaml");
        std::fs::write(dir.path().join(".check-it.json"), "{\"schema_version\": 1}")
            .expect("write json");

        let result = resolve_layer_file(dir.path(), ".check-it", LayerOrigin::Project);

        match result {
            Err(ConfigError::ConflictingLayerFiles { layer, files }) => {
                assert_eq!(layer, LayerOrigin::Project);
                assert_eq!(files.len(), 2);
            }
            other => panic!("expected ConflictingLayerFiles, got {other:?}"),
        }
    }
}
