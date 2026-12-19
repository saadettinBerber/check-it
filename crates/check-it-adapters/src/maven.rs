//! Shared Maven command construction and Java module grouping for `final` adapters.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use check_it_core::{DiffScope, StepSpec, ToolOutcome};
use check_it_platform::{CommandSpec, normalize_relative_path};

use crate::context::{apply_step_env, env_error};
use crate::java_ast::is_java_source;
use crate::tool_catalog::ManagedJar;

pub(crate) const JAVA_FINAL_LOG: &str = "java-final.log";
pub(crate) const CLASSPATH_REL: &str = "target/classpath.txt";

pub(crate) fn require_pom_xml(workspace_root: &Path, tool: &str) -> Result<(), ToolOutcome> {
    if workspace_root.join("pom.xml").is_file() {
        Ok(())
    } else {
        Err(env_error(
            tool,
            "missing pom.xml in workspace root".to_owned(),
        ))
    }
}

pub(crate) fn missing_jar_error(tool: &str, jar: ManagedJar) -> ToolOutcome {
    env_error(
        tool,
        format!("missing {}; set {}", jar.file_name, jar.env_key),
    )
}

pub(crate) fn group_changed_java_by_module(
    scope: Option<&DiffScope>,
) -> BTreeMap<String, Vec<String>> {
    let mut grouped: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (path, _) in scope.into_iter().flat_map(DiffScope::iter) {
        if !is_java_source(path) {
            continue;
        }
        let rel = normalize_relative_path(path);
        grouped
            .entry(module_of_java_path(&rel).to_owned())
            .or_default()
            .push(rel);
    }
    grouped
}

pub(crate) fn module_dir(root: &Path, module: &str) -> PathBuf {
    if module.is_empty() {
        root.to_path_buf()
    } else {
        root.join(module)
    }
}

pub(crate) fn mvn_classpath_args<'a>(modules: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let list: Vec<&str> = modules.into_iter().collect();
    let mut args = vec!["-q".to_owned()];
    append_project_list(&mut args, &list);
    args.extend(
        [
            "-am",
            "process-test-classes",
            "dependency:build-classpath",
            "-Dmdep.outputFile=target/classpath.txt",
        ]
        .into_iter()
        .map(str::to_owned),
    );
    args
}

pub(crate) fn build_mvn_command(step: &StepSpec, root: &Path, args: Vec<String>) -> CommandSpec {
    apply_step_env(CommandSpec::new("mvn").current_dir(root).args(args), step)
}

fn module_of_java_path(rel_path: &str) -> &str {
    for segment in ["src/main/java/", "src/test/java/"] {
        if rel_path.starts_with(segment) {
            return "";
        }
        let needle = format!("/{segment}");
        if let Some(pos) = rel_path.find(&needle) {
            return &rel_path[..pos];
        }
    }
    ""
}

fn append_project_list(args: &mut Vec<String>, modules: &[&str]) {
    if modules.is_empty() || modules.iter().any(|module| module.is_empty()) {
        return;
    }
    args.push("-pl".to_owned());
    args.push(modules.join(","));
}
