use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use check_it_core::{
    ConfigLayer, DefaultsLayer, FlowGroup, FlowSpec, LayerOrigin, ShadowRule, StepKind, StepLayer,
};
use check_it_platform::{PlatformDirs, TargetOs};

use crate::error::ConfigError;
use crate::schema::{ConfigFormat, LayerContext, parse_layer_str};

const SUPPORTED_EXTENSIONS: [&str; 3] = ["yaml", "yml", "json"];
const GLOBAL_STEM: &str = "config";
const PROJECT_STEM: &str = ".check-it";
const GIT_DIR_STEM: &str = "check-it";
const LOCAL_STEM: &str = ".check-it.local";
const RUST_MARKER: &str = "Cargo.toml";
const JAVA_MARKERS: [&str; 4] = [
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "src/main/java",
];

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

/// Returns the built-in default Rust and Java configuration layer.
pub fn embedded_default_layer() -> ConfigLayer {
    let rust_flow = rust_check_flow();
    let rust_final = rust_final_flow();
    let flows = BTreeMap::from([
        ("rust-check".to_owned(), rust_flow.clone()),
        ("java-check".to_owned(), java_check_flow()),
        ("check".to_owned(), rust_flow),
        ("rust-final".to_owned(), rust_final.clone()),
        ("java-final".to_owned(), java_final_flow()),
        ("final".to_owned(), rust_final),
    ]);
    ConfigLayer {
        origin: LayerOrigin::Embedded,
        steps: default_steps(),
        flows,
        shadow_rules: default_shadow_rules(),
        defaults: DefaultsLayer::default(),
    }
}

/// Loads the embedded default layer followed by discovered global, project, git-dir, and local layers.
pub fn load_layers(paths: &LayerPaths, os: TargetOs) -> Result<Vec<ConfigLayer>, ConfigError> {
    let mut embedded = embedded_default_layer();
    select_default_flows(&mut embedded, &paths.project_root);
    let mut layers = vec![embedded];
    for slot in layer_slots(paths) {
        if let Some(layer) = load_optional_layer(slot, os)? {
            layers.push(layer);
        }
    }
    Ok(layers)
}

/// Resolves the optional config file path for every layer slot in discovery order.
pub fn resolve_layer_files(
    paths: &LayerPaths,
) -> Result<Vec<(LayerOrigin, Option<PathBuf>)>, ConfigError> {
    let slots = layer_slots(paths);
    let mut resolved = Vec::with_capacity(slots.len());
    for slot in slots {
        let path = resolve_layer_file(slot.dir, slot.stem, slot.origin)?;
        resolved.push((slot.origin, path));
    }
    Ok(resolved)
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

fn default_steps() -> BTreeMap<String, StepLayer> {
    let specs: [(&str, &[&str]); 9] = [
        ("rustfmt", &["cargo", "rustfmt"]),
        ("clippy", &["cargo", "cargo-clippy"]),
        ("google-java-format", &["java"]),
        ("checkstyle", &["java"]),
        ("law-of-demeter", &[]),
        ("clean-sensor", &[]),
        ("cargo-mutants", &["cargo", "cargo-mutants", "git"]),
        ("pit", &["mvn"]),
        ("error-prone", &["java", "javac", "mvn"]),
    ];
    specs
        .into_iter()
        .map(|(tool, reqs)| (tool.to_owned(), default_builtin_step(tool, reqs)))
        .collect()
}

fn default_shadow_rules() -> Vec<ShadowRule> {
    vec![
        ShadowRule {
            error_rule: "methodLengthError".to_owned(),
            warning_rule: "methodLengthWarning".to_owned(),
        },
        ShadowRule {
            error_rule: "statementCountError".to_owned(),
            warning_rule: "methodLengthWarning".to_owned(),
        },
    ]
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

fn rust_check_flow() -> FlowSpec {
    parallel_diff_flow(&["rustfmt", "clippy"])
}

fn java_check_flow() -> FlowSpec {
    parallel_diff_flow(&["google-java-format", "checkstyle", "law-of-demeter"])
}

fn rust_final_flow() -> FlowSpec {
    serial_diff_flow(&["cargo-mutants"])
}

fn java_final_flow() -> FlowSpec {
    serial_diff_flow(&["pit", "error-prone"])
}

fn parallel_diff_flow(steps: &[&str]) -> FlowSpec {
    FlowSpec {
        groups: vec![FlowGroup::Parallel(
            steps.iter().map(|item| (*item).to_owned()).collect(),
        )],
        diff_scoped: true,
    }
}

fn serial_diff_flow(steps: &[&str]) -> FlowSpec {
    FlowSpec {
        groups: vec![FlowGroup::Serial(
            steps.iter().map(|item| (*item).to_owned()).collect(),
        )],
        diff_scoped: true,
    }
}

fn select_default_flows(embedded: &mut ConfigLayer, project_root: &Path) {
    if !project_root.join(RUST_MARKER).exists() && has_java_marker(project_root) {
        embedded.flows.insert("check".to_owned(), java_check_flow());
        embedded.flows.insert("final".to_owned(), java_final_flow());
    }
}

fn has_java_marker(project_root: &Path) -> bool {
    JAVA_MARKERS
        .iter()
        .any(|marker| project_root.join(marker).exists())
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
