use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use check_it_adapters::{AdapterContext, write_merged_clippy_toml};
use tempfile::TempDir;

#[test]
fn merges_embedded_defaults_with_project_clippy_toml_using_toml_parser() {
    let tmp = TempDir::new().expect("tempdir");
    let workspace = tmp.path().join("repo");
    let target = workspace.join("target");
    fs::create_dir_all(&target).expect("create target");
    fs::write(
        workspace.join("clippy.toml"),
        "too-many-lines-threshold = 99\ncustom-flag = \"keep-me\"\n",
    )
    .expect("write project clippy.toml");

    let ctx = AdapterContext {
        workspace_root: workspace,
        target_dir: Some(target.clone()),
        git_dir: None,
        temp_dir: tmp.path().join("fallback"),
    };
    let conf_dir = write_merged_clippy_toml(&ctx).expect("merge clippy.toml");

    assert_eq!(conf_dir, target.join("check-it"));
    let table = read_toml_table(&conf_dir.join("clippy.toml"));
    assert_embedded_keys_win(&table);
    assert_eq!(
        table.get("custom-flag").and_then(toml::Value::as_str),
        Some("keep-me")
    );
}

#[test]
fn does_not_rewrite_clippy_toml_when_content_is_unchanged() {
    let tmp = TempDir::new().expect("tempdir");
    let target = tmp.path().join("target");
    fs::create_dir_all(&target).expect("create target");
    let ctx = AdapterContext {
        workspace_root: tmp.path().to_path_buf(),
        target_dir: Some(target),
        git_dir: None,
        temp_dir: tmp.path().join("fallback"),
    };

    let conf_dir = write_merged_clippy_toml(&ctx).expect("first write");
    let conf_file = conf_dir.join("clippy.toml");
    let past = SystemTime::now() - Duration::from_secs(120);
    set_mtime(&conf_file, past);
    let mtime_before = fs::metadata(&conf_file).expect("meta").modified().expect("m");

    write_merged_clippy_toml(&ctx).expect("second write");
    let mtime_after = fs::metadata(&conf_file).expect("meta").modified().expect("m");

    assert_eq!(mtime_before, mtime_after);
}

#[test]
fn writes_via_unique_temp_file_and_falls_back_when_target_missing() {
    let tmp = TempDir::new().expect("tempdir");
    let git_dir = tmp.path().join(".git");
    fs::create_dir_all(&git_dir).expect("create git dir");
    let git_ctx = AdapterContext {
        workspace_root: tmp.path().to_path_buf(),
        target_dir: Some(tmp.path().join("missing-target")),
        git_dir: Some(git_dir.clone()),
        temp_dir: tmp.path().join("fallback-tmp"),
    };

    let git_conf = write_merged_clippy_toml(&git_ctx).expect("git fallback");
    assert_eq!(git_conf, git_dir.join("check-it"));
    assert_no_temp_files(&git_conf);

    let temp_root = tmp.path().join("fallback-tmp");
    let temp_ctx = AdapterContext {
        workspace_root: tmp.path().to_path_buf(),
        target_dir: Some(tmp.path().join("missing-target")),
        git_dir: Some(tmp.path().join("missing-git")),
        temp_dir: temp_root.clone(),
    };
    let temp_conf = write_merged_clippy_toml(&temp_ctx).expect("temp fallback");
    assert_eq!(temp_conf, temp_root.join("check-it"));
    assert_no_temp_files(&temp_conf);
}

fn read_toml_table(path: &Path) -> toml::Table {
    let content = fs::read_to_string(path).expect("read merged clippy.toml");
    toml::from_str(&content).expect("valid toml")
}

fn assert_embedded_keys_win(table: &toml::Table) {
    assert_eq!(table.get("too-many-lines-threshold").and_then(|v| v.as_integer()), Some(4));
    assert_eq!(
        table.get("too-many-arguments-threshold").and_then(|v| v.as_integer()),
        Some(3)
    );
    assert_eq!(table.get("max-fn-params-bools").and_then(|v| v.as_integer()), Some(0));
    for key in [
        "allow-unwrap-in-tests",
        "allow-expect-in-tests",
        "allow-panic-in-tests",
        "allow-print-in-tests",
        "allow-dbg-in-tests",
    ] {
        assert_eq!(table.get(key).and_then(toml::Value::as_bool), Some(true));
    }
}

fn set_mtime(path: &Path, time: SystemTime) {
    let file = fs::File::options().write(true).open(path).expect("open");
    file.set_modified(time).expect("set_modified");
}

fn assert_no_temp_files(dir: &Path) {
    assert!(dir.join("clippy.toml").exists());
    for entry in fs::read_dir(dir).expect("read_dir") {
        let name = entry.expect("entry").file_name().to_string_lossy().into_owned();
        assert!(!name.ends_with(".tmp"), "stray temp file left: {name}");
    }
}
