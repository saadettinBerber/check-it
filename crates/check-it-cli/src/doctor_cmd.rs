//! Diagnostics and optional managed JAR installation for `check-it doctor`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use check_it_adapters::doctor::{DoctorReport, DoctorRequest, JarCheck, JarHealth, run_doctor};
use check_it_adapters::tool_catalog::{
    CHECKSTYLE_JAR, DATAFLOW_ERRORPRONE_JAR, ERROR_PRONE_CORE_JAR, GOOGLE_JAVA_FORMAT_JAR,
    MANAGED_JARS, ManagedJar, PITEST_JUNIT5_JAR,
};
use check_it_config::resolve_layer_file;
use check_it_core::{EffectiveConfig, FlowGroup, LayerOrigin, StepKind, StepSpec, merge_layers};
use check_it_git::{GitInspector, GitRepoInfo};
use check_it_platform::{CommandRunner, PlatformDirs, SystemCommandRunner, find_executable};

use crate::cli::{CliRequest, DoctorOptions};
use crate::pipeline::{
    PipelineOutput, load_config_layers, project_root_for, resolve_cwd, resolve_platform_dirs,
};
use crate::preflight::layer_label;

const LEGACY_JAVA_CHECK_DIR: &str = ".local/share/java-check";
const ACTIVE_FLOWS: [&str; 2] = ["check", "final"];

/// Injectable runtime boundary for running doctor checks in tests.
pub struct DoctorRuntime<'a> {
    pub data_dir_override: Option<&'a Path>,
    pub jars_override: Option<&'a [ManagedJar]>,
    pub runner: &'a dyn CommandRunner,
    pub find_tool: &'a dyn Fn(&str) -> Option<PathBuf>,
}

struct DoctorContext {
    dirs: PlatformDirs,
    layer_files: Vec<(LayerOrigin, Option<PathBuf>)>,
    request: DoctorRequest,
}

pub(crate) fn run_doctor_command(
    request: &CliRequest,
    options: DoctorOptions,
) -> Result<PipelineOutput, String> {
    let runtime = DoctorRuntime {
        data_dir_override: None,
        jars_override: None,
        runner: &SystemCommandRunner,
        find_tool: &find_executable,
    };
    execute_doctor_with(request, options, &runtime)
}

/// Runs `doctor` using explicit runtime collaborators and optional JAR catalog override.
pub fn execute_doctor_with(
    request: &CliRequest,
    options: DoctorOptions,
    runtime: &DoctorRuntime<'_>,
) -> Result<PipelineOutput, String> {
    let ctx = build_doctor_context(request, options, runtime)?;
    let report = run_doctor(&ctx.request, runtime.runner, |name| {
        (runtime.find_tool)(name)
    });
    let stdout = render_doctor_report(&ctx, &report);
    if report.is_healthy() {
        return Ok(healthy_output(stdout));
    }
    let stderr = format!("{}\n", report.error_summary().join("\n"));
    Ok(unhealthy_output(stdout, stderr))
}

struct DoctorRequestInput<'a> {
    dirs: &'a PlatformDirs,
    effective: &'a EffectiveConfig,
    options: DoctorOptions,
    jars_override: Option<&'a [ManagedJar]>,
}

fn build_doctor_context(
    request: &CliRequest,
    options: DoctorOptions,
    runtime: &DoctorRuntime<'_>,
) -> Result<DoctorContext, String> {
    let cwd = resolve_cwd(request)?;
    let dirs = doctor_dirs(request, runtime.data_dir_override);
    let repo = GitInspector::system().repo_info(&cwd).ok();
    let project_root = project_root_for(&cwd, repo.as_ref());
    let layers = load_config_layers(&dirs, &project_root, repo.as_ref())?;
    let effective = merge_layers(&layers).map_err(|err| err.to_string())?;
    let layer_files = collect_layer_files(&dirs, &project_root, repo.as_ref())?;
    let input = DoctorRequestInput {
        dirs: &dirs,
        effective: &effective,
        options,
        jars_override: runtime.jars_override,
    };
    let request = build_doctor_request(&input);
    Ok(DoctorContext {
        dirs,
        layer_files,
        request,
    })
}

fn doctor_dirs(request: &CliRequest, data_dir_override: Option<&Path>) -> PlatformDirs {
    let mut dirs = resolve_platform_dirs(request);
    if let Some(data_dir) = data_dir_override {
        dirs.data_dir = data_dir.to_path_buf();
    }
    dirs
}

fn collect_layer_files(
    dirs: &PlatformDirs,
    project_root: &Path,
    repo: Option<&GitRepoInfo>,
) -> Result<Vec<(LayerOrigin, Option<PathBuf>)>, String> {
    let slots = doctor_layer_slots(dirs, project_root, repo);
    let mut resolved = Vec::with_capacity(slots.len());
    for (dir, stem, origin) in slots {
        let path = resolve_layer_file(dir, stem, origin).map_err(|err| err.to_string())?;
        resolved.push((origin, path));
    }
    Ok(resolved)
}

fn doctor_layer_slots<'a>(
    dirs: &'a PlatformDirs,
    project_root: &'a Path,
    repo: Option<&'a GitRepoInfo>,
) -> Vec<(&'a Path, &'static str, LayerOrigin)> {
    let mut slots = vec![
        (dirs.config_dir.as_path(), "config", LayerOrigin::Global),
        (project_root, ".check-it", LayerOrigin::Project),
    ];
    if let Some(info) = repo {
        slots.push((
            info.git_dir.as_path(),
            "check-it",
            LayerOrigin::WorktreeGitDir,
        ));
        slots.push((
            info.worktree_root.as_path(),
            ".check-it.local",
            LayerOrigin::WorktreeLocal,
        ));
    }
    slots
}

fn build_doctor_request(input: &DoctorRequestInput<'_>) -> DoctorRequest {
    let steps = select_steps(input.effective, input.options);
    let managed_jars = match input.jars_override {
        Some(jars) => jars.to_vec(),
        None => select_managed_jars(&steps, input.options),
    };
    DoctorRequest {
        data_dir: input.dirs.data_dir.clone(),
        legacy_dir: resolve_legacy_dir(),
        step_env: collect_step_env(&steps),
        required_tools: collect_required_tools(&steps),
        managed_jars,
        install: input.options.install,
        check_all: input.options.check_all && input.jars_override.is_none(),
    }
}

fn select_steps(effective: &EffectiveConfig, options: DoctorOptions) -> Vec<&StepSpec> {
    if options.check_all {
        return effective.steps.values().collect();
    }
    let step_ids = collect_active_step_ids(effective);
    step_ids
        .into_iter()
        .filter_map(|id| effective.steps.get(id))
        .filter(|step| step.enabled)
        .collect()
}

fn collect_active_step_ids(effective: &EffectiveConfig) -> BTreeSet<&str> {
    let mut ids = BTreeSet::new();
    for flow_name in ACTIVE_FLOWS {
        let Some(flow) = effective.flows.get(flow_name) else {
            continue;
        };
        for group in &flow.groups {
            ids.extend(group_step_ids(group));
        }
    }
    ids
}

fn group_step_ids(group: &FlowGroup) -> impl Iterator<Item = &str> {
    let names = match group {
        FlowGroup::Parallel(items) | FlowGroup::Serial(items) => items,
    };
    names.iter().map(String::as_str)
}

fn collect_required_tools(steps: &[&StepSpec]) -> Vec<String> {
    let unique: BTreeSet<&str> = steps
        .iter()
        .flat_map(|step| step.requires.iter().map(String::as_str))
        .collect();
    unique.into_iter().map(str::to_owned).collect()
}

fn collect_step_env(steps: &[&StepSpec]) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    for step in steps {
        env.extend(step.env.iter().map(|(k, v)| (k.clone(), v.clone())));
    }
    env
}

fn select_managed_jars(steps: &[&StepSpec], options: DoctorOptions) -> Vec<ManagedJar> {
    if options.check_all {
        return MANAGED_JARS.to_vec();
    }
    let mut jars = Vec::new();
    for step in steps {
        append_jars_for_step(&mut jars, step);
    }
    jars
}

fn append_jars_for_step(jars: &mut Vec<ManagedJar>, step: &StepSpec) {
    let StepKind::Builtin { tool } = &step.kind else {
        return;
    };
    for jar in jars_for_builtin_tool(tool) {
        if !jars.iter().any(|item| item.file_name == jar.file_name) {
            jars.push(*jar);
        }
    }
}

fn jars_for_builtin_tool(tool: &str) -> &'static [ManagedJar] {
    match tool {
        "checkstyle" => &[CHECKSTYLE_JAR],
        "google-java-format" => &[GOOGLE_JAVA_FORMAT_JAR],
        "error-prone" => &[ERROR_PRONE_CORE_JAR, DATAFLOW_ERRORPRONE_JAR],
        "pit" => &[PITEST_JUNIT5_JAR],
        _ => &[],
    }
}

fn resolve_legacy_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|home| PathBuf::from(home).join(LEGACY_JAVA_CHECK_DIR))
}

fn render_doctor_report(ctx: &DoctorContext, report: &DoctorReport) -> String {
    let mut out = String::from("check-it doctor\n");
    append_dirs(&mut out, &ctx.dirs);
    append_layer_files(&mut out, &ctx.layer_files);
    append_tools(&mut out, report);
    append_jars(&mut out, &report.jars);
    out
}

fn append_dirs(out: &mut String, dirs: &PlatformDirs) {
    out.push_str("directories:\n");
    out.push_str(&format!("  config: {}\n", dirs.config_dir.display()));
    out.push_str(&format!("  data: {}\n", dirs.data_dir.display()));
    out.push_str(&format!("  temp: {}\n", dirs.temp_dir.display()));
}

fn append_layer_files(out: &mut String, layers: &[(LayerOrigin, Option<PathBuf>)]) {
    out.push_str("config layers:\n");
    for (origin, path) in layers {
        let label = layer_label(*origin);
        match path {
            Some(file) => out.push_str(&format!("  {label}: {}\n", file.display())),
            None => out.push_str(&format!("  {label}: (none)\n")),
        }
    }
}

fn append_tools(out: &mut String, report: &DoctorReport) {
    out.push_str("tools:\n");
    for tool in &report.tools {
        match &tool.found {
            Some(path) => out.push_str(&format!("  OK {} ({})\n", tool.name, path.display())),
            None => out.push_str(&format!("  MISSING {}\n", tool.name)),
        }
    }
    if report.curl_missing {
        out.push_str("  MISSING curl (required for --install)\n");
    }
}

fn append_jars(out: &mut String, jars: &[JarCheck]) {
    out.push_str("jars:\n");
    if jars.is_empty() {
        out.push_str("  (none required)\n");
        return;
    }
    for check in jars {
        out.push_str(&format_jar_line(check));
        out.push('\n');
    }
}

fn format_jar_line(check: &JarCheck) -> String {
    let installed = if check.installed { " (installed)" } else { "" };
    let status = format_jar_health(&check.health);
    let base = format!(
        "  {} ({}) {status}{installed}",
        check.jar.name, check.jar.file_name
    );
    match &check.error {
        Some(err) => format!("{base} — {err}"),
        None => base,
    }
}

fn format_jar_health(health: &JarHealth) -> String {
    match health {
        JarHealth::EnvOverrideValid { path } => format!("OK [env: {}]", path.display()),
        JarHealth::EnvOverrideInvalid { path, reason } => {
            format!("INVALID [env: {}]: {reason}", path.display())
        }
        JarHealth::PresentData { path } => format!("OK [data: {}]", path.display()),
        JarHealth::PresentLegacy { path } => format!("OK [legacy: {}]", path.display()),
        JarHealth::Missing => "MISSING".to_owned(),
        JarHealth::ChecksumMismatch {
            path,
            expected,
            actual,
        } => format!(
            "MISMATCH [{}]: expected {expected}, got {actual}",
            path.display()
        ),
    }
}

fn healthy_output(stdout: String) -> PipelineOutput {
    PipelineOutput {
        stdout,
        stderr: String::new(),
        exit_code: 0,
    }
}

fn unhealthy_output(stdout: String, stderr: String) -> PipelineOutput {
    PipelineOutput {
        stdout,
        stderr,
        exit_code: 2,
    }
}
