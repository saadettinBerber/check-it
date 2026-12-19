use std::path::PathBuf;

use check_it_platform::{PlatformDirInputs, PlatformDirOverrides, PlatformDirs, TargetOs};

#[test]
fn resolves_default_config_and_temp_dirs_for_macos_linux_and_windows() {
    let inputs = PlatformDirInputs {
        home: PathBuf::from("/home/alice"),
        config_base: None,
        temp_base: Some(PathBuf::from("/tmp/base")),
    };
    let no_overrides = PlatformDirOverrides::default();

    let mac = PlatformDirs::for_os_with_overrides(TargetOs::MacOs, &inputs, &no_overrides);
    let linux = PlatformDirs::for_os_with_overrides(TargetOs::Linux, &inputs, &no_overrides);
    let win = PlatformDirs::for_os_with_overrides(TargetOs::Windows, &inputs, &no_overrides);

    assert_eq!(mac.os.config_key(), "macos");
    assert_eq!(
        mac.config_dir,
        PathBuf::from("/home/alice")
            .join("Library")
            .join("Application Support")
            .join("check-it")
    );
    assert_eq!(
        linux.config_dir,
        PathBuf::from("/home/alice")
            .join(".config")
            .join("check-it")
    );
    assert_eq!(
        win.config_dir,
        PathBuf::from("/home/alice")
            .join("AppData")
            .join("Roaming")
            .join("check-it")
    );
    assert_eq!(
        mac.temp_dir,
        PathBuf::from("/tmp/base").join("check-it-warnings")
    );
    assert_eq!(
        linux.temp_dir,
        PathBuf::from("/tmp/base").join("check-it-warnings")
    );
    assert_eq!(
        win.temp_dir,
        PathBuf::from("/tmp/base").join("check-it-warnings")
    );
}

#[test]
fn respects_non_empty_overrides_and_ignores_blank_overrides() {
    let inputs = PlatformDirInputs {
        home: PathBuf::from("/home/alice"),
        config_base: Some(PathBuf::from("/xdg/config")),
        temp_base: Some(PathBuf::from("/tmp/base")),
    };
    let explicit = PlatformDirOverrides {
        config_dir: Some(PathBuf::from("/custom/config")),
        temp_dir: Some(PathBuf::from("/custom/temp")),
    };
    let blank = PlatformDirOverrides {
        config_dir: Some(PathBuf::from("   ")),
        temp_dir: Some(PathBuf::from("")),
    };

    let overridden = PlatformDirs::for_os_with_overrides(TargetOs::Linux, &inputs, &explicit);
    let fallback = PlatformDirs::for_os_with_overrides(TargetOs::Linux, &inputs, &blank);

    assert_eq!(overridden.config_dir, PathBuf::from("/custom/config"));
    assert_eq!(overridden.temp_dir, PathBuf::from("/custom/temp"));
    assert_eq!(
        fallback.config_dir,
        PathBuf::from("/xdg/config").join("check-it")
    );
    assert_eq!(
        fallback.temp_dir,
        PathBuf::from("/tmp/base").join("check-it-warnings")
    );
}
