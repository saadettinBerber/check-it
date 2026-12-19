mod common;

use std::collections::BTreeMap;
use std::path::Path;

use check_it_adapters::java_ast::{
    MethodRange, changed_method_ranges, class_name_from_path, is_java_source, is_java_test_source,
    lod_targets, parse_checkstyle_ast, run_checkstyle_ast,
};
use check_it_core::{FileDiff, LineRange, ScopeMode};
use check_it_platform::PlatformError;
use common::{RecordingRunner, command_output};

const NESTED_AST: &str = "\
COMPILATION_UNIT -> COMPILATION_UNIT [1:0]
|--PACKAGE_DEF -> package [1:0]
|--CLASS_DEF -> CLASS_DEF [3:0]
|   |--IDENT -> Outer [3:6]
|   `--OBJBLOCK -> OBJBLOCK [3:12]
|       |--CTOR_DEF -> CTOR_DEF [4:4]
|       |   `--SLIST -> { [4:12]
|       |       `--RCURLY -> } [6:4]
|       |--METHOD_DEF -> METHOD_DEF [8:4]
|       |   |--IDENT -> compute [8:16]
|       |   `--SLIST -> { [8:26]
|       |       |--LAMBDA -> -> [9:12]
|       |       |   `--METHOD_DEF -> METHOD_DEF [10:16]
|       |       |       `--IDENT -> innerLambda [10:28]
|       |       `--RCURLY -> } [12:4]
|       `--RECORD_DEF -> RECORD_DEF [14:4]
|           |--IDENT -> Pair [14:11]
|           |--RECORD_COMPONENTS -> ( [14:15]
|           |   `--RPAREN -> ) [15:25]
|           `--OBJBLOCK -> OBJBLOCK [15:27]
|               |--COMPACT_CTOR_DEF -> COMPACT_CTOR_DEF [16:8]
|               |   `--SLIST -> { [16:13]
|               |       `--RCURLY -> } [18:8]
|               `--METHOD_DEF -> METHOD_DEF [20:8]
|                   |--IDENT -> sum [20:20]
|                   `--SLIST -> { [20:26]
|                       `--RCURLY -> } [22:8]
";

fn expected_nested_ranges() -> Vec<MethodRange> {
    vec![
        method_range("com.acme.Outer", "<init>", (4, 6, 3)),
        method_range("com.acme.Outer", "compute", (8, 12, 3)),
        header_range("com.acme.Outer$Pair", 14, 15),
        method_range("com.acme.Outer$Pair", "<init>", (16, 18, 14)),
        method_range("com.acme.Outer$Pair", "sum", (20, 22, 14)),
    ]
}

fn method_range(class_name: &str, method_name: &str, lines: (usize, usize, usize)) -> MethodRange {
    MethodRange {
        class_name: class_name.to_owned(),
        method_name: method_name.to_owned(),
        start: lines.0,
        end: lines.1,
        type_line: lines.2,
        is_record_header: false,
    }
}

fn header_range(class_name: &str, type_line: usize, end: usize) -> MethodRange {
    MethodRange {
        class_name: class_name.to_owned(),
        method_name: String::new(),
        start: type_line,
        end,
        type_line,
        is_record_header: true,
    }
}

fn line_at(line: usize) -> LineRange {
    LineRange::new(line, line).expect("valid line range")
}

#[test]
fn parses_nested_methods_ctors_and_record_headers_from_checkstyle_ast() {
    let file_path = "module/src/main/java/com/acme/Outer.java";

    let ranges = parse_checkstyle_ast(file_path, NESTED_AST);

    assert_eq!(class_name_from_path(file_path), "com.acme.Outer");
    assert!(is_java_source(file_path));
    assert!(!is_java_test_source(file_path));
    assert!(is_java_test_source("src/test/java/com/acme/OuterTest.java"));
    assert!(!is_java_source("src/main/java/com/acme/package-info.java"));
    assert!(!is_java_source("src/main/java/module-info.java"));
    assert_eq!(ranges, expected_nested_ranges());
}

fn map_with_duplicate_sum(
    file_path: &str,
    base: &[MethodRange],
) -> BTreeMap<String, Vec<MethodRange>> {
    let mut with_dup = base.to_vec();
    with_dup.push(method_range("com.acme.Outer$Pair", "sum", (24, 26, 14)));
    BTreeMap::from([(file_path.to_owned(), with_dup)])
}

fn method_names(ranges: &[MethodRange]) -> Vec<&str> {
    ranges.iter().map(|r| r.method_name.as_str()).collect()
}

#[test]
fn maps_diff_lines_to_changed_methods_and_lod_targets() {
    let file_path = "src/main/java/com/acme/Outer.java";
    let all_ranges = parse_checkstyle_ast(file_path, NESTED_AST);
    let diff = FileDiff::Tracked(vec![line_at(9), line_at(15), line_at(21)]);

    let changed = changed_method_ranges(&all_ranges, &diff);
    let by_file = map_with_duplicate_sum(file_path, &changed);

    assert_eq!(method_names(&changed), vec!["compute", "", "sum"]);
    assert_eq!(
        lod_targets(&by_file, ScopeMode::ChangedLines),
        vec!["com.acme.Outer#compute", "com.acme.Outer$Pair#sum"]
    );
    let whole = lod_targets(&by_file, ScopeMode::WholeFile);
    assert_eq!(whole, vec!["com.acme.Outer"]);
    assert_eq!(
        changed_method_ranges(&all_ranges, &FileDiff::WholeFile),
        all_ranges
    );
}

#[test]
fn returns_environment_error_when_ast_command_fails() {
    let jar = Path::new("/tools/checkstyle.jar");
    let files = vec!["src/main/java/com/acme/Outer.java".to_owned()];

    let exit_runner = RecordingRunner::returning(command_output(2, "", "bad syntax"));
    let exit_err = run_checkstyle_ast(jar, &files, &exit_runner).expect_err("non-zero exit");
    assert!(exit_err.contains("bad syntax"), "got: {exit_err}");

    let spawn_runner = RecordingRunner::failing(|| PlatformError::SpawnNotFound {
        program: "java".to_owned(),
    });
    let spawn_err = run_checkstyle_ast(jar, &files, &spawn_runner).expect_err("spawn error");
    assert!(spawn_err.contains("java"), "got: {spawn_err}");
}
