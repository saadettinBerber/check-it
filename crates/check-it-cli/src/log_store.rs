//! Warning-log directory resolution, 7-day pruning, and timestamped log writes.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use check_it_core::{
    Finding, LogCandidate, SEVEN_DAYS_SECS, WarningLogMeta, format_warning_log,
    select_logs_to_prune,
};

const WARNING_DIR_NAME: &str = "check-it-warnings";
const CARGO_TARGET_DIR_ENV: &str = "CARGO_TARGET_DIR";
const MAX_SEQ_ATTEMPTS: u32 = 1_000;

static LOG_SEQ: AtomicU32 = AtomicU32::new(0);

/// Resolves the warning-log directory following the non-polluting fallback chain.
pub fn resolve_log_dir(workspace_root: &Path, git_dir: Option<&Path>, temp_dir: &Path) -> PathBuf {
    if let Some(target_dir) = cargo_target_dir_override(workspace_root) {
        return target_dir.join(WARNING_DIR_NAME);
    }
    if has_cargo_target_root(workspace_root) {
        return workspace_root.join("target").join(WARNING_DIR_NAME);
    }
    if let Some(dir) = git_dir {
        return dir.join(WARNING_DIR_NAME);
    }
    temp_dir.to_path_buf()
}

/// Returns `CARGO_TARGET_DIR` resolved against `workspace_root` when set and non-blank.
pub fn cargo_target_dir_override(workspace_root: &Path) -> Option<PathBuf> {
    let raw = std::env::var_os(CARGO_TARGET_DIR_ENV)?;
    if raw.to_string_lossy().trim().is_empty() {
        return None;
    }
    let path = PathBuf::from(raw);
    if path.is_relative() {
        Some(workspace_root.join(path))
    } else {
        Some(path)
    }
}

/// Removes `.log` files older than seven days when `log_dir` already exists.
pub fn prune_old_logs(log_dir: &Path) -> Result<(), String> {
    if !log_dir.is_dir() {
        return Ok(());
    }
    let candidates = collect_log_candidates(log_dir)?;
    let now = current_epoch_secs();
    let plan = select_logs_to_prune(&candidates, now, SEVEN_DAYS_SECS);
    for file_name in plan.remove {
        remove_stale_log(&log_dir.join(file_name))?;
    }
    Ok(())
}

/// Writes `warnings` to a unique timestamped `.log` file inside `log_dir`.
pub fn write_warning_log(log_dir: &Path, warnings: &[Finding]) -> Result<PathBuf, String> {
    ensure_log_dir(log_dir)?;
    let timestamp = format_utc_timestamp(current_epoch_secs());
    let pid = std::process::id();
    for _ in 0..MAX_SEQ_ATTEMPTS {
        let meta = next_log_meta(&timestamp, pid);
        if let Some(path) = try_write_log_entry(log_dir, &meta, warnings)? {
            return Ok(path);
        }
    }
    Err(format!(
        "failed to allocate unique warning log in {}",
        log_dir.display()
    ))
}

fn ensure_log_dir(log_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(log_dir).map_err(|err| {
        format!(
            "failed to create warning log dir {}: {err}",
            log_dir.display()
        )
    })
}

fn next_log_meta(timestamp: &str, pid: u32) -> WarningLogMeta {
    WarningLogMeta {
        timestamp: timestamp.to_owned(),
        pid,
        seq: LOG_SEQ.fetch_add(1, Ordering::Relaxed),
    }
}

fn try_write_log_entry(
    log_dir: &Path,
    meta: &WarningLogMeta,
    warnings: &[Finding],
) -> Result<Option<PathBuf>, String> {
    let entry = format_warning_log(meta, warnings);
    let path = log_dir.join(&entry.file_name);
    if try_write_new_file(&path, entry.content.as_bytes())? {
        Ok(Some(path))
    } else {
        Ok(None)
    }
}

/// Formats a Unix epoch timestamp in UTC as `YYYY-MM-DD_HH-MM-SS`.
pub fn format_utc_timestamp(epoch_secs: u64) -> String {
    let days = i64::try_from(epoch_secs / 86_400).unwrap_or(0);
    let time_of_day = epoch_secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = time_of_day / 3_600;
    let minute = (time_of_day % 3_600) / 60;
    let second = time_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}_{hour:02}-{minute:02}-{second:02}")
}

fn has_cargo_target_root(workspace_root: &Path) -> bool {
    workspace_root.join("Cargo.toml").is_file() || workspace_root.join("target").is_dir()
}

fn collect_log_candidates(log_dir: &Path) -> Result<Vec<LogCandidate>, String> {
    let entries = fs::read_dir(log_dir).map_err(|err| {
        format!(
            "failed to read warning log dir {}: {err}",
            log_dir.display()
        )
    })?;
    let mut candidates = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| format!("failed to inspect warning log entry: {err}"))?;
        if let Some(candidate) = entry_to_candidate(&entry) {
            candidates.push(candidate);
        }
    }
    Ok(candidates)
}

fn entry_to_candidate(entry: &fs::DirEntry) -> Option<LogCandidate> {
    let path = entry.path();
    if path.extension().and_then(|ext| ext.to_str()) != Some("log") {
        return None;
    }
    let meta = entry.metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    let modified = meta.modified().ok()?;
    let modified_epoch_secs = modified.duration_since(UNIX_EPOCH).ok()?.as_secs();
    let file_name = entry.file_name().to_str()?.to_owned();
    Some(LogCandidate {
        file_name,
        modified_epoch_secs,
    })
}

fn remove_stale_log(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!(
            "failed to remove stale log {}: {err}",
            path.display()
        )),
    }
}

fn try_write_new_file(path: &Path, bytes: &[u8]) -> Result<bool, String> {
    let mut file = match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        Err(err) => {
            return Err(format!(
                "failed to write warning log {}: {err}",
                path.display()
            ));
        }
    };
    file.write_all(bytes)
        .map_err(|err| format!("failed to write warning log {}: {err}", path.display()))?;
    Ok(true)
}

fn current_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let shifted = days_since_epoch + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    let adjusted_year = if month <= 2 { year + 1 } else { year };
    (
        adjusted_year,
        u32::try_from(month).unwrap_or(1),
        u32::try_from(day).unwrap_or(1),
    )
}

#[cfg(test)]
mod tests {
    use super::format_utc_timestamp;

    #[test]
    fn formats_unix_epoch_and_leap_day_in_utc() {
        assert_eq!(format_utc_timestamp(0), "1970-01-01_00-00-00");
        assert_eq!(format_utc_timestamp(1_709_251_199), "2024-02-29_23-59-59");
    }
}
