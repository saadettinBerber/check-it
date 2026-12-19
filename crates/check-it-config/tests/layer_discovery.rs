use std::path::Path;

use check_it_config::{LayerPaths, RepoPaths, load_layers};
use check_it_core::{EnvPatch, FlowGroup, FlowSpec, LayerOrigin, StepKind, merge_layers};
use check_it_platform::{PlatformDirs, TargetOs};
use tempfile::TempDir;

struct TempLayerFixture {
    _root: TempDir,
    paths: LayerPaths,
}

impl TempLayerFixture {
    fn new() -> Self {
        let root = TempDir::new().expect("temp dir should be created");
        let base = root.path();
        let global_dir = base.join("global");
        let project_root = base.join("project");
        let git_dir = base.join("git");
        let worktree_root = base.join("worktree");
        for dir in [&global_dir, &project_root, &git_dir, &worktree_root] {
            std::fs::create_dir_all(dir).expect("layer dir should be created");
        }
        let dirs = PlatformDirs {
            os: TargetOs::MacOs,
            config_dir: global_dir,
            temp_dir: base.join("tmp"),
        };
        let repo = RepoPaths {
            project_root,
            git_dir: Some(git_dir),
            worktree_root: Some(worktree_root),
        };
        Self {
            _root: root,
            paths: LayerPaths::from_platform(&dirs, repo),
        }
    }

    fn write(&self, path: PathBufOrRef<'_>, content: &str) {
        let target = match path {
            PathBufOrRef::Global(name) => self.paths.global_dir.join(name),
            PathBufOrRef::Project(name) => self.paths.project_root.join(name),
            PathBufOrRef::GitDir(name) => self.paths.git_dir.as_ref().expect("git dir").join(name),
            PathBufOrRef::Local(name) => self
                .paths
                .worktree_root
                .as_ref()
                .expect("worktree root")
                .join(name),
        };
        write_file(&target, content);
    }
}

enum PathBufOrRef<'a> {
    Global(&'a str),
    Project(&'a str),
    GitDir(&'a str),
    Local(&'a str),
}

fn write_file(path: &Path, content: &str) {
    std::fs::write(path, content).expect("fixture file should be written");
}

#[test]
fn discovers_layers_in_global_project_git_dir_local_order() {
    let fixture = TempLayerFixture::new();
    fixture.write(PathBufOrRef::Global("config.yaml"), "schema_version: 1\n");
    fixture.write(
        PathBufOrRef::Project(".check-it.yml"),
        "schema_version: 1\n",
    );
    fixture.write(
        PathBufOrRef::GitDir("check-it.json"),
        r#"{"schema_version": 1}"#,
    );
    fixture.write(
        PathBufOrRef::Local(".check-it.local.yaml"),
        "schema_version: 1\n",
    );

    let layers = load_layers(&fixture.paths, TargetOs::Linux).expect("layers should load");
    let origins: Vec<LayerOrigin> = layers.iter().map(|layer| layer.origin).collect();

    assert_eq!(
        origins,
        vec![
            LayerOrigin::Embedded,
            LayerOrigin::Global,
            LayerOrigin::Project,
            LayerOrigin::WorktreeGitDir,
            LayerOrigin::WorktreeLocal,
        ]
    );
    assert_eq!(
        layers[0].flows.get("check"),
        Some(&FlowSpec {
            groups: vec![FlowGroup::Parallel(vec![
                "rustfmt".to_owned(),
                "clippy".to_owned(),
            ])],
            diff_scoped: true,
        })
    );
    assert_eq!(
        layers[0].steps["rustfmt"].kind,
        Some(StepKind::Builtin {
            tool: "rustfmt".to_owned()
        })
    );
    assert_eq!(
        layers[0].steps["rustfmt"].requires,
        Some(vec!["cargo".to_owned(), "rustfmt".to_owned()])
    );
}

#[test]
fn flattens_active_os_block_per_layer_without_overriding_higher_layers() {
    let fixture = TempLayerFixture::new();
    fixture.write(
        PathBufOrRef::Global("config.yaml"),
        r#"
schema_version: 1
steps:
  clippy:
    timeout_secs: 30
    env:
      MODE: "global-base"
      KEEP: "global"
    os:
      macos:
        timeout_secs: 45
        env:
          MODE: "global-macos"
          MAC_ONLY: "yes"
      windows:
        timeout_secs: 99
"#,
    );
    fixture.write(
        PathBufOrRef::Local(".check-it.local.yaml"),
        r#"
schema_version: 1
steps:
  clippy:
    timeout_secs: 15
    env:
      MODE: "local-base"
"#,
    );

    let layers = load_layers(&fixture.paths, TargetOs::MacOs).expect("layers should load");
    assert_eq!(layers[1].steps["clippy"].timeout_secs, Some(45));
    assert_eq!(
        layers[1].steps["clippy"].env.get("MODE"),
        Some(&EnvPatch::Set("global-macos".to_owned()))
    );
    assert_eq!(
        layers[1].steps["clippy"].env.get("MAC_ONLY"),
        Some(&EnvPatch::Set("yes".to_owned()))
    );

    let merged = merge_layers(&layers).expect("layers should merge cleanly");
    let clippy = &merged.steps["clippy"];
    assert_eq!(clippy.timeout_secs, Some(15));
    assert_eq!(
        clippy.env.get("MODE").map(String::as_str),
        Some("local-base")
    );
    assert_eq!(clippy.env.get("KEEP").map(String::as_str), Some("global"));
    assert_eq!(clippy.env.get("MAC_ONLY").map(String::as_str), Some("yes"));
}
