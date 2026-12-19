//! Operating system classification and platform directory resolution.

use std::path::{Path, PathBuf};

const APP_DIR_NAME: &str = "check-it";
const WARNING_DIR_NAME: &str = "check-it-warnings";
const CONFIG_DIR_ENV: &str = "CHECK_IT_CONFIG_DIR";
const TEMP_DIR_ENV: &str = "CHECK_IT_TEMP_DIR";

/// Supported host and target operating system families.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetOs {
    MacOs,
    Linux,
    Windows,
}

impl TargetOs {
    /// Returns the operating system targeted by the current build.
    pub const fn current() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self::MacOs
        }
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            Self::Linux
        }
    }

    /// Returns the stable configuration key for this operating system.
    pub const fn config_key(self) -> &'static str {
        match self {
            Self::MacOs => "macos",
            Self::Linux => "linux",
            Self::Windows => "windows",
        }
    }
}

/// Base directory inputs used to compute default platform directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformDirInputs {
    pub home: PathBuf,
    pub config_base: Option<PathBuf>,
    pub temp_base: Option<PathBuf>,
}

/// Explicit directory overrides; empty or whitespace-only paths are ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlatformDirOverrides {
    pub config_dir: Option<PathBuf>,
    pub temp_dir: Option<PathBuf>,
}

/// Resolved configuration and warning-log temporary directories for a target OS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformDirs {
    pub os: TargetOs,
    pub config_dir: PathBuf,
    pub temp_dir: PathBuf,
}

impl PlatformDirs {
    /// Detects directories for the current OS using system defaults and `CHECK_IT_*` overrides.
    pub fn detect() -> Self {
        let inputs = PlatformDirInputs {
            home: dirs::home_dir().unwrap_or_else(std::env::temp_dir),
            config_base: dirs::config_dir(),
            temp_base: Some(std::env::temp_dir()),
        };
        let overrides = PlatformDirOverrides {
            config_dir: std::env::var_os(CONFIG_DIR_ENV).map(PathBuf::from),
            temp_dir: std::env::var_os(TEMP_DIR_ENV).map(PathBuf::from),
        };
        Self::for_os_with_overrides(TargetOs::current(), &inputs, &overrides)
    }

    /// Resolves `config_dir` and `temp_dir` for `os`, applying non-blank overrides.
    pub fn for_os_with_overrides(
        os: TargetOs,
        inputs: &PlatformDirInputs,
        overrides: &PlatformDirOverrides,
    ) -> Self {
        let config_dir = non_empty_path(overrides.config_dir.as_deref())
            .unwrap_or_else(|| default_config_dir(os, inputs));
        let temp_dir = non_empty_path(overrides.temp_dir.as_deref())
            .unwrap_or_else(|| default_temp_dir(inputs));
        Self {
            os,
            config_dir,
            temp_dir,
        }
    }
}

fn default_config_dir(os: TargetOs, inputs: &PlatformDirInputs) -> PathBuf {
    let base = non_empty_path(inputs.config_base.as_deref())
        .unwrap_or_else(|| fallback_config_base(os, &inputs.home));
    base.join(APP_DIR_NAME)
}

fn fallback_config_base(os: TargetOs, home: &Path) -> PathBuf {
    match os {
        TargetOs::MacOs => home.join("Library").join("Application Support"),
        TargetOs::Linux => home.join(".config"),
        TargetOs::Windows => home.join("AppData").join("Roaming"),
    }
}

fn default_temp_dir(inputs: &PlatformDirInputs) -> PathBuf {
    let base = non_empty_path(inputs.temp_base.as_deref()).unwrap_or_else(std::env::temp_dir);
    base.join(WARNING_DIR_NAME)
}

fn non_empty_path(candidate: Option<&Path>) -> Option<PathBuf> {
    let path = candidate?;
    if path.to_string_lossy().trim().is_empty() {
        return None;
    }
    Some(path.to_path_buf())
}
