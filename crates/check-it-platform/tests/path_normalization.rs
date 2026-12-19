use std::path::{Path, PathBuf};

use check_it_platform::{canonicalize_or_lexical, normalize_lexical, normalize_relative_path};

#[test]
fn normalizes_backslashes_and_strips_windows_extended_prefix() {
    let extended = normalize_relative_path(r"\\?\C:\repo\src\.\lib.rs");
    let unc = normalize_relative_path(r"\\?\UNC\server\share\repo\src\lib.rs");
    let relative = normalize_relative_path(r".\src\.\core\lib.rs");
    let leading = normalize_relative_path("././src//main.rs");

    assert_eq!(extended, "C:/repo/src/lib.rs");
    assert_eq!(unc, "//server/share/repo/src/lib.rs");
    assert_eq!(relative, "src/core/lib.rs");
    assert_eq!(leading, "src/main.rs");
}

#[test]
fn resolves_dot_and_parent_segments_lexically_when_path_missing() {
    let relative = normalize_lexical(Path::new("missing/a/b/../c/./d.rs"));
    let clamped_root = normalize_lexical(Path::new("/../../alpha/./beta"));
    let leading_parents = normalize_lexical(Path::new("../../alpha/beta"));

    assert_eq!(relative, PathBuf::from("missing/a/c/d.rs"));
    assert_eq!(clamped_root, PathBuf::from("/alpha/beta"));
    assert_eq!(leading_parents, PathBuf::from("../../alpha/beta"));
}

#[test]
fn canonicalizes_existing_path_and_strips_relative_dot_slash() -> std::io::Result<()> {
    let temp = tempfile::tempdir()?;
    let src_dir = temp.path().join("src");
    let nested = src_dir.join("lib.rs");
    std::fs::create_dir_all(&src_dir)?;
    std::fs::write(&nested, "pub fn ok() {}\n")?;

    let with_dot_slash = temp.path().join(".").join("src").join(".").join("lib.rs");
    let resolved = canonicalize_or_lexical(&with_dot_slash);
    let missing = temp.path().join("src").join("..").join("missing.rs");
    let missing_resolved = canonicalize_or_lexical(&missing);

    assert!(resolved.ends_with(Path::new("src").join("lib.rs")));
    assert!(!resolved.to_string_lossy().starts_with(r"\\?\"));
    assert_eq!(missing_resolved, temp.path().join("missing.rs"));
    Ok(())
}
