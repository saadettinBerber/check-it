//! Unified diff (`-U0`) hunk parser.

use std::collections::BTreeMap;

use check_it_core::LineRange;

use crate::error::GitError;

/// Parses `-U0` unified diff output into per-file changed line ranges.
pub fn parse_unified_diff_hunks(_diff: &str) -> Result<BTreeMap<String, Vec<LineRange>>, GitError> {
    Ok(BTreeMap::new())
}

#[cfg(test)]
mod tests {
    use super::parse_unified_diff_hunks;
    use check_it_core::LineRange;

    fn range(start: usize, end: usize) -> LineRange {
        LineRange::new(start, end).expect("valid test line range")
    }

    #[test]
    fn parses_added_and_modified_line_ranges() {
        let diff = "\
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

        let hunks = parse_unified_diff_hunks(diff).expect("valid diff parses");

        assert_eq!(hunks.len(), 1);
        assert_eq!(hunks.get("src/lib.rs"), Some(&vec![range(3, 3), range(11, 13)]));
    }

    #[test]
    fn pure_deletion_hunk_marks_both_neighbor_lines() {
        let diff = "\
diff --git a/src/main.rs b/src/main.rs
--- a/src/main.rs
+++ b/src/main.rs
@@ -5,2 +4,0 @@
-removed one
-removed two
@@ -1 +0,0 @@
-removed top
";

        let hunks = parse_unified_diff_hunks(diff).expect("valid deletion diff parses");

        assert_eq!(hunks.get("src/main.rs"), Some(&vec![range(4, 5), range(1, 1)]));
    }

    #[test]
    fn strips_trailing_tab_from_paths_with_spaces() {
        let diff = "\
diff --git a/src/my file.rs b/src/my file.rs
--- a/src/my file.rs\t
+++ b/src/my file.rs\t
@@ -2 +2,2 @@
-old
+new one
+new two
";

        let hunks = parse_unified_diff_hunks(diff).expect("diff with spaces parses");

        assert_eq!(hunks.get("src/my file.rs"), Some(&vec![range(2, 3)]));
    }
}
