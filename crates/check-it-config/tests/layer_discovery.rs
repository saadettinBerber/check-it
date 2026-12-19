use std::path::Path;

use check_it_config::{LayerPaths, RepoPaths, embedded_default_layer, load_layers};
use check_it_core::{
    ConfigLayer, EnvPatch, FlowGroup, FlowSpec, LayerOrigin, ShadowRule, StepKind, merge_layers,
};
use check_it_platform::{PlatformDirs, TargetOs};
use tempfile::TempDir;

const GLOBAL_OS_OVERRIDE_YAML: &str = r#"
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
"#;

const LOCAL_BASE_OVERRIDE_YAML: &str = r#"
schema_version: 1
steps:
  clippy:
    timeout_secs: 15
    env:
      MODE: "local-base"
"#;

struct TempLayerFixture {
    _root: TempDir,
    paths: LayerPaths,
}

impl TempLayerFixture {
    fn new() -> Self {
        let root = TempDir::new().expect("temp dir should be created");
        let base = root.path();
        let (global_dir, project_root) = (base.join("global"), base.join("project"));
        let (git_dir, worktree_root) = (base.join("git"), base.join("worktree"));
        create_dirs(&[&global_dir, &project_root, &git_dir, &worktree_root]);
        let dirs = PlatformDirs {
            os: TargetOs::MacOs,
            config_dir: global_dir,
            data_dir: base.join("data"),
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

    fn write(&self, slot: LayerFile<'_>, content: &str) {
        let target = match slot {
            LayerFile::Global(name) => self.paths.global_dir.join(name),
            LayerFile::Project(name) => self.paths.project_root.join(name),
            LayerFile::GitDir(name) => self.paths.git_dir.as_ref().expect("git dir").join(name),
            LayerFile::Local(name) => self
                .paths
                .worktree_root
                .as_ref()
                .expect("worktree root")
                .join(name),
        };
        std::fs::write(&target, content).expect("fixture file should be written");
    }
}

enum LayerFile<'a> {
    Global(&'a str),
    Project(&'a str),
    GitDir(&'a str),
    Local(&'a str),
}

fn create_dirs(dirs: &[&Path]) {
    for dir in dirs {
        std::fs::create_dir_all(dir).expect("layer dir should be created");
    }
}

#[test]
fn discovers_layers_in_global_project_git_dir_local_order() {
    let fixture = TempLayerFixture::new();
    fixture.write(LayerFile::Global("config.yaml"), "schema_version: 1\n");
    fixture.write(LayerFile::Project(".check-it.yml"), "schema_version: 1\n");
    fixture.write(
        LayerFile::GitDir("check-it.json"),
        r#"{"schema_version": 1}"#,
    );
    fixture.write(
        LayerFile::Local(".check-it.local.yaml"),
        "schema_version: 1\n",
    );
    let layers = load_layers(&fixture.paths, TargetOs::Linux).expect("layers should load");
    let origins: Vec<LayerOrigin> = layers.iter().map(|layer| layer.origin).collect();
    assert_eq!(origins, expected_order());
    assert_embedded_defaults(&layers[0]);
}

fn expected_order() -> Vec<LayerOrigin> {
    vec![
        LayerOrigin::Embedded,
        LayerOrigin::Global,
        LayerOrigin::Project,
        LayerOrigin::WorktreeGitDir,
        LayerOrigin::WorktreeLocal,
    ]
}

fn assert_embedded_defaults(embedded: &ConfigLayer) {
    assert_eq!(
        embedded.flows.get("check"),
        Some(&FlowSpec {
            groups: vec![FlowGroup::Parallel(vec![
                "rustfmt".to_owned(),
                "clippy".to_owned(),
            ])],
            diff_scoped: true,
        })
    );
    assert_eq!(
        embedded.steps["rustfmt"].kind,
        Some(StepKind::Builtin {
            tool: "rustfmt".to_owned()
        })
    );
    assert_eq!(
        embedded.steps["rustfmt"].requires,
        Some(vec!["cargo".to_owned(), "rustfmt".to_owned()])
    );
}

#[test]
fn flattens_active_os_block_per_layer_without_overriding_higher_layers() {
    let fixture = TempLayerFixture::new();
    fixture.write(LayerFile::Global("config.yaml"), GLOBAL_OS_OVERRIDE_YAML);
    fixture.write(
        LayerFile::Local(".check-it.local.yaml"),
        LOCAL_BASE_OVERRIDE_YAML,
    );
    let layers = load_layers(&fixture.paths, TargetOs::MacOs).expect("layers should load");
    assert_flattened_global_layer(&layers[1]);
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

fn assert_flattened_global_layer(global: &ConfigLayer) {
    assert_eq!(global.steps["clippy"].timeout_secs, Some(45));
    assert_eq!(
        global.steps["clippy"].env.get("MODE"),
        Some(&EnvPatch::Set("global-macos".to_owned()))
    );
    assert_eq!(
        global.steps["clippy"].env.get("MAC_ONLY"),
        Some(&EnvPatch::Set("yes".to_owned()))
    );
}

#[test]
fn embedded_defaults_include_rust_and_java_flows_with_shadow_rules() {
    let embedded = embedded_default_layer();
    let rust_flow = parallel_flow(&["rustfmt", "clippy"]);
    let java_flow = parallel_flow(&["google-java-format", "checkstyle", "law-of-demeter"]);
    assert_eq!(embedded.flows.get("rust-check"), Some(&rust_flow));
    assert_eq!(embedded.flows.get("java-check"), Some(&java_flow));
    assert_eq!(embedded.flows.get("check"), Some(&rust_flow));
    assert_eq!(
        embedded.steps["google-java-format"].requires,
        Some(vec!["java".to_owned()])
    );
    assert_eq!(
        embedded.steps["checkstyle"].requires,
        Some(vec!["java".to_owned()])
    );
    assert_eq!(embedded.steps["law-of-demeter"].requires, Some(Vec::new()));
    assert_eq!(embedded.shadow_rules, expected_shadow_rules());
}

#[test]
fn selects_java_check_flow_for_maven_gradle_and_java_source_markers() {
    let java_flow = parallel_flow(&["google-java-format", "checkstyle", "law-of-demeter"]);
    let rust_flow = parallel_flow(&["rustfmt", "clippy"]);
    for marker in ["pom.xml", "build.gradle", "build.gradle.kts"] {
        assert_marker_selects_flow(&[marker], &java_flow);
    }
    assert_dir_marker_selects_flow("src/main/java", &java_flow);
    assert_marker_selects_flow(&["Cargo.toml", "pom.xml"], &rust_flow);
    assert_marker_selects_flow(&[], &rust_flow);
}

fn parallel_flow(steps: &[&str]) -> FlowSpec {
    FlowSpec {
        groups: vec![FlowGroup::Parallel(
            steps.iter().map(|s| (*s).to_owned()).collect(),
        )],
        diff_scoped: true,
    }
}

fn expected_shadow_rules() -> Vec<ShadowRule> {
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

fn assert_marker_selects_flow(files: &[&str], expected: &FlowSpec) {
    let fixture = TempLayerFixture::new();
    for file in files {
        fixture.write(LayerFile::Project(file), "");
    }
    let layers = load_layers(&fixture.paths, TargetOs::Linux).expect("layers should load");
    assert_eq!(layers[0].origin, LayerOrigin::Embedded);
    assert_eq!(layers[0].flows.get("check"), Some(expected));
}

fn assert_dir_marker_selects_flow(rel_dir: &str, expected: &FlowSpec) {
    let fixture = TempLayerFixture::new();
    std::fs::create_dir_all(fixture.paths.project_root.join(rel_dir)).expect("create marker dir");
    let layers = load_layers(&fixture.paths, TargetOs::Linux).expect("layers should load");
    assert_eq!(layers[0].origin, LayerOrigin::Embedded);
    assert_eq!(layers[0].flows.get("check"), Some(expected));
}

#[test]
fn embedded_defaults_include_rust_and_java_final_flows() {
    let embedded = embedded_default_layer();
    let rust_final = serial_flow(&["cargo-mutants"]);
    let java_final = serial_flow(&["pit", "error-prone"]);
    assert_eq!(embedded.flows.get("rust-final"), Some(&rust_final));
    assert_eq!(embedded.flows.get("java-final"), Some(&java_final));
    assert_eq!(embedded.flows.get("final"), Some(&rust_final));
    assert_step_requires(
        &embedded,
        "cargo-mutants",
        &["cargo", "cargo-mutants", "git"],
    );
    assert_step_requires(&embedded, "pit", &["mvn"]);
    assert_step_requires(&embedded, "error-prone", &["java", "javac", "mvn"]);
}

#[test]
fn selects_java_final_flow_for_maven_gradle_and_java_markers() {
    let java_final = serial_flow(&["pit", "error-prone"]);
    let rust_final = serial_flow(&["cargo-mutants"]);
    for marker in ["pom.xml", "build.gradle", "build.gradle.kts"] {
        assert_marker_selects_final_flow(&[marker], &java_final);
    }
    assert_dir_marker_selects_final_flow("src/main/java", &java_final);
    assert_marker_selects_final_flow(&["Cargo.toml", "pom.xml"], &rust_final);
    assert_marker_selects_final_flow(&[], &rust_final);
    assert_user_final_flow_overrides_embedded();
}

fn serial_flow(steps: &[&str]) -> FlowSpec {
    FlowSpec {
        groups: vec![FlowGroup::Serial(
            steps.iter().map(|s| (*s).to_owned()).collect(),
        )],
        diff_scoped: true,
    }
}

fn assert_step_requires(layer: &ConfigLayer, step: &str, expected: &[&str]) {
    let reqs = expected.iter().map(|item| (*item).to_owned()).collect();
    assert_eq!(layer.steps[step].requires, Some(reqs));
}

fn assert_marker_selects_final_flow(files: &[&str], expected: &FlowSpec) {
    let fixture = TempLayerFixture::new();
    for file in files {
        fixture.write(LayerFile::Project(file), "");
    }
    let layers = load_layers(&fixture.paths, TargetOs::Linux).expect("layers should load");
    assert_eq!(layers[0].origin, LayerOrigin::Embedded);
    assert_eq!(layers[0].flows.get("final"), Some(expected));
}

fn assert_dir_marker_selects_final_flow(rel_dir: &str, expected: &FlowSpec) {
    let fixture = TempLayerFixture::new();
    std::fs::create_dir_all(fixture.paths.project_root.join(rel_dir)).expect("create marker dir");
    let layers = load_layers(&fixture.paths, TargetOs::Linux).expect("layers should load");
    assert_eq!(layers[0].origin, LayerOrigin::Embedded);
    assert_eq!(layers[0].flows.get("final"), Some(expected));
}

fn assert_user_final_flow_overrides_embedded() {
    let fixture = TempLayerFixture::new();
    fixture.write(LayerFile::Project("pom.xml"), "");
    fixture.write(
        LayerFile::Project(".check-it.yaml"),
        "schema_version: 1\nflows:\n  final:\n    diff_scoped: true\n    serial: [\"error-prone\"]\n",
    );
    let layers = load_layers(&fixture.paths, TargetOs::Linux).expect("layers should load");
    let merged = merge_layers(&layers).expect("merge layers");
    assert_eq!(
        merged.flows.get("final"),
        Some(&serial_flow(&["error-prone"]))
    );
}
