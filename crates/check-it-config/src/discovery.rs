use std::path::{Path, PathBuf};

use check_it_core::{ConfigLayer, LayerOrigin};
use check_it_platform::{PlatformDirs, TargetOs};

use crate::error::ConfigError;

const SUPPORTED_EXTENSIONS: [&str; 3] = ["yaml", "yml", "json"];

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

/// Loads the embedded default layer followed by discovered global, project, git-dir, and local layers.
pub fn load_layers(_paths: &LayerPaths, _os: TargetOs) -> Result<Vec<ConfigLayer>, ConfigError> {
    Ok(Vec::new())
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

#[cfg(test)]
mod tests {
    use check_it_core::LayerOrigin;
    use tempfile::TempDir;

    use super::resolve_layer_file;
    use crate::error::ConfigError;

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
