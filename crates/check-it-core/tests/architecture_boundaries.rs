use std::fs;
use std::path::{Path, PathBuf};

const FORBIDDEN_CORE_TOKENS: [&str; 17] = [
    "std::fs",
    "std::process",
    "std::env",
    "println!",
    "eprintln!",
    "ExitCode",
    "rustfmt",
    "clippy",
    "checkstyle",
    "google-java-format",
    "law-of-demeter",
    "cargo-mutants",
    "error-prone",
    "pitest",
    "macos",
    "windows",
    "linux",
];

#[test]
fn core_cargo_toml_has_zero_dependencies() {
    let manifest_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let content = fs::read_to_string(&manifest_path).expect("read check-it-core Cargo.toml");

    let deps = dependency_names(&content);

    assert!(
        deps.is_empty(),
        "check-it-core must have zero dependencies, found: {deps:?}"
    );
}

#[test]
fn core_src_has_no_io_or_process_or_os_or_tool_names() {
    let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rs_files(&src_dir, &mut files);
    let mut violations = Vec::new();
    for path in files {
        collect_token_violations(&path, &mut violations);
    }
    assert!(
        violations.is_empty(),
        "forbidden tokens in check-it-core prod code: {violations:?}"
    );
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read src dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

#[test]
fn workspace_dag_flows_one_direction() {
    let crates_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates directory");
    let mut violations = Vec::new();
    for entry in fs::read_dir(crates_dir).expect("read crates dir") {
        let manifest = entry.expect("dir entry").path().join("Cargo.toml");
        if manifest.is_file() {
            check_crate_manifest(&manifest, &mut violations);
        }
    }
    assert!(
        violations.is_empty(),
        "workspace dependency boundary violations: {violations:?}"
    );
}

fn collect_token_violations(path: &Path, violations: &mut Vec<String>) {
    let source = fs::read_to_string(path).expect("read rust source");
    assert_cfg_test_only_at_tail(path, &source);
    let prod = strip_cfg_test_tail(&source).to_ascii_lowercase();
    for token in FORBIDDEN_CORE_TOKENS {
        if prod.contains(&token.to_ascii_lowercase()) {
            violations.push(format!("{}: {token}", path.display()));
        }
    }
}

fn assert_cfg_test_only_at_tail(path: &Path, source: &str) {
    let hits: Vec<usize> = source
        .lines()
        .enumerate()
        .filter(|(_, line)| line.trim_start().starts_with("#[cfg(test)]"))
        .map(|(idx, _)| idx + 1)
        .collect();
    assert!(
        hits.len() <= 1,
        "{} has multiple #[cfg(test)] blocks at lines {hits:?}",
        path.display()
    );
    if let Some(&first) = hits.first() {
        let next = source.lines().nth(first).unwrap_or_default().trim_start();
        assert!(
            next.starts_with("mod tests"),
            "{}: #[cfg(test)] at line {first} must guard trailing `mod tests`",
            path.display()
        );
    }
}

fn strip_cfg_test_tail(source: &str) -> &str {
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        if line.trim_start().starts_with("#[cfg(test)]") {
            return &source[..offset];
        }
        offset += line.len();
    }
    source
}

fn check_crate_manifest(manifest: &Path, violations: &mut Vec<String>) {
    let content = fs::read_to_string(manifest).expect("read Cargo.toml");
    let crate_name = manifest
        .parent()
        .and_then(|dir| dir.file_name())
        .and_then(|name| name.to_str())
        .expect("crate directory name");
    let deps = dependency_names(&content);
    let Some(owner_rank) = layer_rank(crate_name) else {
        violations.push(format!("unclassified workspace crate: {crate_name}"));
        return;
    };
    for dep in deps {
        if let Some(dep_rank) = layer_rank(&dep)
            && dep_rank >= owner_rank
        {
            violations.push(format!(
                "{crate_name} (rank {owner_rank}) depends on {dep} (rank {dep_rank})"
            ));
        }
    }
}

fn layer_rank(crate_name: &str) -> Option<u8> {
    match crate_name {
        "check-it-core" => Some(0),
        "check-it-platform" => Some(1),
        "check-it-git" | "check-it-config" | "check-it-adapters" => Some(2),
        "check-it-cli" => Some(3),
        _ => None,
    }
}

fn dependency_names(toml_text: &str) -> Vec<String> {
    let mut in_deps = false;
    let mut deps = Vec::new();
    for line in toml_text.lines().map(str::trim) {
        if let Some(section) = parse_section_header(line) {
            in_deps = is_prod_deps_section(section);
            continue;
        }
        if in_deps && let Some(name) = parse_dep_key(line) {
            deps.push(name);
        }
    }
    deps
}

fn is_prod_deps_section(section: &str) -> bool {
    section == "dependencies"
        || section == "build-dependencies"
        || (section.starts_with("target.")
            && (section.ends_with(".dependencies") || section.ends_with(".build-dependencies")))
}

fn parse_section_header(line: &str) -> Option<&str> {
    line.strip_prefix('[')?.strip_suffix(']')
}

fn parse_dep_key(line: &str) -> Option<String> {
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let key = line.split('=').next()?.trim();
    let crate_name = key.split('.').next()?.trim();
    (!crate_name.is_empty()).then(|| crate_name.to_owned())
}
