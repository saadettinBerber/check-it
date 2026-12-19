//! Unified diff (`-U0`) hunk parser.

use std::collections::BTreeMap;

use check_it_core::LineRange;
use check_it_platform::normalize_relative_path;

use crate::error::GitError;

const FILE_HEADER_PREFIX: &str = "+++ b/";
const DEV_NULL_HEADER: &str = "+++ /dev/null";
const DIFF_SECTION_PREFIX: &str = "diff --git ";
const HUNK_PREFIX: &str = "@@ ";
const HUNK_SUFFIX: &str = " @@";

enum DiffTarget {
    None,
    DevNull,
    File(String),
}

/// Parses `-U0` unified diff output into per-file changed line ranges.
pub fn parse_unified_diff_hunks(diff: &str) -> Result<BTreeMap<String, Vec<LineRange>>, GitError> {
    let mut ranges_by_file: BTreeMap<String, Vec<LineRange>> = BTreeMap::new();
    let mut target = DiffTarget::None;

    for raw_line in diff.lines() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        process_diff_line(line, &mut target, &mut ranges_by_file)?;
    }

    Ok(ranges_by_file)
}

fn process_diff_line(
    line: &str,
    target: &mut DiffTarget,
    ranges_by_file: &mut BTreeMap<String, Vec<LineRange>>,
) -> Result<(), GitError> {
    if line.starts_with(DIFF_SECTION_PREFIX) {
        *target = DiffTarget::None;
        return Ok(());
    }
    if let Some(next_target) = parse_file_header(line) {
        *target = next_target;
        return Ok(());
    }
    if line.starts_with(HUNK_PREFIX) {
        record_hunk_line(line, target, ranges_by_file)?;
    }
    Ok(())
}

fn parse_file_header(line: &str) -> Option<DiffTarget> {
    if line == DEV_NULL_HEADER {
        return Some(DiffTarget::DevNull);
    }
    let raw_path = line.strip_prefix(FILE_HEADER_PREFIX)?;
    let trimmed = raw_path.strip_suffix('\t').unwrap_or(raw_path);
    Some(DiffTarget::File(normalize_relative_path(trimmed)))
}

fn record_hunk_line(
    line: &str,
    target: &DiffTarget,
    ranges_by_file: &mut BTreeMap<String, Vec<LineRange>>,
) -> Result<(), GitError> {
    match target {
        DiffTarget::DevNull => Ok(()),
        DiffTarget::None => Err(invalid_diff("hunk appeared before file header")),
        DiffTarget::File(path) => {
            let range = parse_hunk_range(line)?;
            ranges_by_file.entry(path.clone()).or_default().push(range);
            Ok(())
        }
    }
}

fn parse_hunk_range(line: &str) -> Result<LineRange, GitError> {
    let header = extract_hunk_header(line)?;
    let new_spec = extract_new_file_spec(header)?;
    let (start, count) = parse_start_and_count(new_spec)?;
    build_line_range(start, count)
}

fn extract_hunk_header(line: &str) -> Result<&str, GitError> {
    let after_open = line
        .strip_prefix(HUNK_PREFIX)
        .ok_or_else(|| invalid_diff("hunk header missing opening @@"))?;
    let (header, _) = after_open
        .split_once(HUNK_SUFFIX)
        .ok_or_else(|| invalid_diff("hunk header missing closing @@"))?;
    Ok(header)
}

fn extract_new_file_spec(header: &str) -> Result<&str, GitError> {
    let mut tokens = header.split_whitespace();
    let _old_spec = tokens
        .next()
        .ok_or_else(|| invalid_diff("hunk header missing old range"))?;
    let raw_new = tokens
        .next()
        .ok_or_else(|| invalid_diff("hunk header missing new range"))?;
    raw_new
        .strip_prefix('+')
        .ok_or_else(|| invalid_diff("hunk new range missing '+' prefix"))
}

fn parse_start_and_count(spec: &str) -> Result<(usize, usize), GitError> {
    match spec.split_once(',') {
        Some((start_str, count_str)) => Ok((parse_number(start_str)?, parse_number(count_str)?)),
        None => Ok((parse_number(spec)?, 1)),
    }
}

fn parse_number(raw: &str) -> Result<usize, GitError> {
    raw.parse::<usize>()
        .map_err(|_| invalid_diff(&format!("invalid hunk number '{raw}'")))
}

fn build_line_range(start: usize, count: usize) -> Result<LineRange, GitError> {
    if count == 0 {
        let low = start.max(1);
        let high = start.saturating_add(1).max(1);
        return LineRange::new(low, high).map_err(|err| invalid_diff(&err.to_string()));
    }
    let end = start
        .checked_add(count - 1)
        .ok_or_else(|| invalid_diff("hunk line range overflow"))?;
    LineRange::new(start, end).map_err(|err| invalid_diff(&err.to_string()))
}

fn invalid_diff(message: &str) -> GitError {
    GitError::InvalidDiff {
        message: message.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::parse_unified_diff_hunks;
    use check_it_core::LineRange;

    fn range(start: usize, end: usize) -> LineRange {
        LineRange::new(start, end).expect("valid test line range")
    }

    const MIXED_DIFF: &str = "\
diff --git a/src/lib.rs b/src/lib.rs
index 1111111..2222222 100644
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -3 +3 @@
-old
+new
@@ -10,0 +11,3 @@
+a
+b
+c
diff --git a/src/deleted.rs b/src/deleted.rs
--- a/src/deleted.rs
+++ /dev/null
@@ -1,2 +0,0 @@
-gone
-gone
";

    #[test]
    fn parses_added_and_modified_line_ranges() {
        let hunks = parse_unified_diff_hunks(MIXED_DIFF).expect("valid diff parses");

        assert_eq!(hunks.len(), 1);
        assert_eq!(
            hunks.get("src/lib.rs"),
            Some(&vec![range(3, 3), range(11, 13)])
        );
    }

    #[test]
    fn pure_deletion_hunk_marks_both_neighbor_lines() {
        let diff = [
            "diff --git a/src/main.rs b/src/main.rs",
            "--- a/src/main.rs\n+++ b/src/main.rs",
            "@@ -5,2 +4,0 @@\n-removed one\n-removed two",
            "@@ -1 +0,0 @@\n-removed top",
        ]
        .join("\n");

        let hunks = parse_unified_diff_hunks(&diff).expect("valid deletion diff parses");

        assert_eq!(
            hunks.get("src/main.rs"),
            Some(&vec![range(4, 5), range(1, 1)])
        );
    }

    #[test]
    fn strips_trailing_tab_from_paths_with_spaces() {
        let diff = [
            "diff --git a/src/my file.rs b/src/my file.rs",
            "--- a/src/my file.rs\t\n+++ b/src/my file.rs\t",
            "@@ -2 +2,2 @@\n-old\n+new one\n+new two",
        ]
        .join("\n");

        let hunks = parse_unified_diff_hunks(&diff).expect("diff with spaces parses");

        assert_eq!(hunks.get("src/my file.rs"), Some(&vec![range(2, 3)]));
    }
}
