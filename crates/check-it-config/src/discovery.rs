use std::path::{Path, PathBuf};

use check_it_core::LayerOrigin;

use crate::error::ConfigError;

const SUPPORTED_EXTENSIONS: [&str; 3] = ["yaml", "yml", "json"];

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
