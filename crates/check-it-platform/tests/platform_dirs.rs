use std::path::PathBuf;

use check_it_platform::{PlatformDirInputs, PlatformDirOverrides, PlatformDirs, TargetOs};

fn sample_inputs(config_base: Option<&str>) -> PlatformDirInputs {
    PlatformDirInputs {
        home: PathBuf::from("/home/alice"),
        config_base: config_base.map(PathBuf::from),
        data_base: None,
        temp_base: Some(PathBuf::from("/tmp/base")),
    }
}

fn inputs_with_data_base(data_base: &str) -> PlatformDirInputs {
    PlatformDirInputs {
        data_base: Some(PathBuf::from(data_base)),
        ..sample_inputs(None)
    }
}

fn resolve_default(os: TargetOs) -> PlatformDirs {
    PlatformDirs::for_os_with_overrides(os, &sample_inputs(None), &PlatformDirOverrides::default())
}

fn path_of(parts: &[&str]) -> PathBuf {
    parts.iter().fold(PathBuf::new(), |acc, p| acc.join(p))
}

#[test]
fn resolves_default_config_and_temp_dirs_for_macos_linux_and_windows() {
    let mac = resolve_default(TargetOs::MacOs);
    let linux = resolve_default(TargetOs::Linux);
    let win = resolve_default(TargetOs::Windows);
    let temp = path_of(&["/tmp/base", "check-it-warnings"]);
    let actual_configs = [mac.config_dir, linux.config_dir, win.config_dir];
    let expected_configs = [
        path_of(&["/home/alice", "Library", "Application Support", "check-it"]),
        path_of(&["/home/alice", ".config", "check-it"]),
        path_of(&["/home/alice", "AppData", "Roaming", "check-it"]),
    ];
    assert_eq!(mac.os.config_key(), "macos");
    assert_eq!(actual_configs, expected_configs);
    assert_eq!(
        [mac.temp_dir, linux.temp_dir, win.temp_dir],
        [temp.clone(), temp.clone(), temp]
    );
}

#[test]
fn respects_non_empty_overrides_and_ignores_blank_overrides() {
    let inputs = sample_inputs(Some("/xdg/config"));
    let explicit = PlatformDirOverrides {
        config_dir: Some(PathBuf::from("/custom/config")),
        data_dir: None,
        temp_dir: Some(PathBuf::from("/custom/temp")),
    };
    let blank = PlatformDirOverrides {
        config_dir: Some(PathBuf::from("   ")),
        data_dir: None,
        temp_dir: Some(PathBuf::from("")),
    };
    let overridden = PlatformDirs::for_os_with_overrides(TargetOs::Linux, &inputs, &explicit);
    let fallback = PlatformDirs::for_os_with_overrides(TargetOs::Linux, &inputs, &blank);
    assert_eq!(overridden.config_dir, PathBuf::from("/custom/config"));
    assert_eq!(overridden.temp_dir, PathBuf::from("/custom/temp"));
    assert_eq!(fallback.config_dir, path_of(&["/xdg/config", "check-it"]));
    assert_eq!(
        fallback.temp_dir,
        path_of(&["/tmp/base", "check-it-warnings"])
    );
}

#[test]
fn resolves_default_data_dir_for_macos_linux_and_windows() {
    let mac = resolve_default(TargetOs::MacOs);
    let linux = resolve_default(TargetOs::Linux);
    let win = resolve_default(TargetOs::Windows);
    let expected = [
        path_of(&["/home/alice", "Library", "Application Support", "check-it"]),
        path_of(&["/home/alice", ".local", "share", "check-it"]),
        path_of(&["/home/alice", "AppData", "Local", "check-it"]),
    ];
    assert_eq!([mac.data_dir, linux.data_dir, win.data_dir], expected);
}

#[test]
fn respects_data_dir_override_and_ignores_blank_override() {
    let inputs = inputs_with_data_base("/xdg/data");
    let explicit = PlatformDirOverrides {
        data_dir: Some(PathBuf::from("/custom/data")),
        ..PlatformDirOverrides::default()
    };
    let blank = PlatformDirOverrides {
        data_dir: Some(PathBuf::from("  \t ")),
        ..PlatformDirOverrides::default()
    };
    let overridden = PlatformDirs::for_os_with_overrides(TargetOs::Linux, &inputs, &explicit);
    let fallback = PlatformDirs::for_os_with_overrides(TargetOs::Linux, &inputs, &blank);
    assert_eq!(overridden.data_dir, PathBuf::from("/custom/data"));
    assert_eq!(fallback.data_dir, path_of(&["/xdg/data", "check-it"]));
}
