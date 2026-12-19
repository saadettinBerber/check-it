use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use check_it_adapters::{AdapterContext, write_merged_clippy_toml};
use tempfile::TempDir;

#[test]
fn merges_embedded_defaults_with_project_clippy_toml_using_toml_parser() {
    let tmp = TempDir::new().expect("tempdir");
    let workspace = tmp.path().join("repo");
    let target = create_dir(&workspace.join("target"));
    let project_toml = "too-many-lines-threshold = 99\ncustom-flag = \"keep-me\"\n";
    fs::write(workspace.join("clippy.toml"), project_toml).expect("write project clippy.toml");

    let ctx = make_ctx(workspace, Some(target.clone()), &tmp);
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
    let target = create_dir(&tmp.path().join("target"));
    let ctx = make_ctx(tmp.path().to_path_buf(), Some(target), &tmp);

    let conf_dir = write_merged_clippy_toml(&ctx).expect("first write");
    let conf_file = conf_dir.join("clippy.toml");
    set_mtime(&conf_file, SystemTime::now() - Duration::from_secs(120));
    let mtime_before = modified_time(&conf_file);

    write_merged_clippy_toml(&ctx).expect("second write");
    assert_eq!(mtime_before, modified_time(&conf_file));
}

#[test]
fn writes_via_unique_temp_file_and_falls_back_when_target_missing() {
    let tmp = TempDir::new().expect("tempdir");
    let missing_target = tmp.path().join("missing-target");
    let git_dir = create_dir(&tmp.path().join(".git"));
    let mut git_ctx = make_ctx(tmp.path().to_path_buf(), Some(missing_target.clone()), &tmp);
    git_ctx.git_dir = Some(git_dir.clone());
    let mut temp_ctx = make_ctx(tmp.path().to_path_buf(), Some(missing_target), &tmp);
    temp_ctx.git_dir = Some(tmp.path().join("missing-git"));

    assert_fallback_dir(&git_ctx, &git_dir.join("check-it"));
    assert_fallback_dir(&temp_ctx, &tmp.path().join("fallback-tmp").join("check-it"));
}

fn create_dir(path: &Path) -> std::path::PathBuf {
    fs::create_dir_all(path).expect("create dir");
    path.to_path_buf()
}

fn make_ctx(
    workspace_root: std::path::PathBuf,
    target_dir: Option<std::path::PathBuf>,
    tmp: &TempDir,
) -> AdapterContext {
    let mut ctx = AdapterContext::new(
        workspace_root,
        tmp.path().join("fallback-tmp"),
        tmp.path().join("data"),
    );
    ctx.target_dir = target_dir;
    ctx
}

fn assert_fallback_dir(ctx: &AdapterContext, expected: &Path) {
    let conf_dir = write_merged_clippy_toml(ctx).expect("fallback write");
    assert_eq!(conf_dir, expected);
    assert_no_temp_files(&conf_dir);
}

fn read_toml_table(path: &Path) -> toml::Table {
    let content = fs::read_to_string(path).expect("read merged clippy.toml");
    toml::from_str(&content).expect("valid toml")
}

fn assert_embedded_keys_win(table: &toml::Table) {
    assert_eq!(table_int(table, "too-many-lines-threshold"), Some(4));
    assert_eq!(table_int(table, "too-many-arguments-threshold"), Some(3));
    assert_eq!(table_int(table, "max-fn-params-bools"), Some(0));
    assert_test_allows_enabled(table);
}

fn table_int(table: &toml::Table, key: &str) -> Option<i64> {
    table.get(key).and_then(toml::Value::as_integer)
}

fn assert_test_allows_enabled(table: &toml::Table) {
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

fn modified_time(path: &Path) -> SystemTime {
    fs::metadata(path).expect("meta").modified().expect("mtime")
}

fn assert_no_temp_files(dir: &Path) {
    assert!(dir.join("clippy.toml").exists());
    for entry in fs::read_dir(dir).expect("read_dir") {
        let name = entry
            .expect("entry")
            .file_name()
            .to_string_lossy()
            .into_owned();
        assert!(!name.ends_with(".tmp"), "stray temp file left: {name}");
    }
}
