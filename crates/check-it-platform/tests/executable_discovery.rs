use std::path::PathBuf;

use check_it_platform::{TargetOs, augmented_path_env, find_executable_in_dirs};

#[test]
fn finds_windows_cmd_and_bat_extensions_for_bare_tool_name() -> std::io::Result<()> {
    let temp = tempfile::tempdir()?;
    let cmd_tool = temp.path().join("linter.cmd");
    let bat_tool = temp.path().join("formatter.bat");
    std::fs::write(&cmd_tool, "@echo off\r\n")?;
    std::fs::write(&bat_tool, "@echo off\r\n")?;
    let dirs = vec![temp.path().to_path_buf()];

    assert_eq!(
        find_executable_in_dirs("linter", &dirs, TargetOs::Windows),
        Some(cmd_tool)
    );
    assert_eq!(
        find_executable_in_dirs("formatter", &dirs, TargetOs::Windows),
        Some(bat_tool)
    );
    assert_eq!(
        find_executable_in_dirs("linter", &dirs, TargetOs::Linux),
        None
    );
    Ok(())
}

fn paths(items: &[&str]) -> Vec<PathBuf> {
    items.iter().map(PathBuf::from).collect()
}

#[test]
fn augments_path_without_duplicates_preserving_search_order() {
    let dirs = paths(&[
        "/first/bin",
        "",
        "/second/bin",
        "/first/bin",
        "/third/bin",
        "/second/bin",
    ]);
    let parsed: Vec<PathBuf> = augmented_path_env(&dirs)
        .map(|value| std::env::split_paths(&value).collect())
        .unwrap_or_default();

    assert_eq!(parsed, paths(&["/first/bin", "/second/bin", "/third/bin"]));
    assert_eq!(augmented_path_env(&[]), None);
}
