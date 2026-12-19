#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use check_it_adapters::AdapterContext;
use check_it_core::{DiffScope, FileDiff, Finding, LayerOrigin, StepKind, StepSpec, ToolOutcome};
use check_it_platform::{CommandOutput, CommandRunner, CommandSpec, PlatformError};

type Responder = Box<dyn Fn(&CommandSpec) -> Result<CommandOutput, PlatformError> + Send + Sync>;

pub struct RecordingRunner {
    calls: Arc<Mutex<Vec<CommandSpec>>>,
    responder: Responder,
}

impl RecordingRunner {
    pub fn returning(output: CommandOutput) -> Self {
        Self::with_fn(move |_| Ok(output.clone()))
    }

    pub fn failing(error_fn: impl Fn() -> PlatformError + Send + Sync + 'static) -> Self {
        Self::with_fn(move |_| Err(error_fn()))
    }

    pub fn with_fn(
        responder: impl Fn(&CommandSpec) -> Result<CommandOutput, PlatformError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            calls: Arc::new(Mutex::new(Vec::new())),
            responder: Box::new(responder),
        }
    }

    pub fn calls(&self) -> Vec<CommandSpec> {
        self.calls
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }
}

impl CommandRunner for RecordingRunner {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, PlatformError> {
        self.calls
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .push(spec.clone());
        (self.responder)(spec)
    }
}

pub fn context_at(root: PathBuf, temp_dir: PathBuf) -> AdapterContext {
    let data_dir = temp_dir.join("data");
    AdapterContext::new(root, temp_dir, data_dir)
}

pub fn builtin_step(id: &str) -> StepSpec {
    StepSpec {
        id: id.to_owned(),
        enabled: true,
        kind: StepKind::Builtin {
            tool: id.to_owned(),
        },
        args: Vec::new(),
        requires: Vec::new(),
        env: BTreeMap::new(),
        working_dir: None,
        timeout_secs: None,
        origin: LayerOrigin::Embedded,
    }
}

pub fn command_output(exit_code: i32, stdout: &str, stderr: &str) -> CommandOutput {
    CommandOutput {
        exit_code,
        stdout: stdout.to_owned(),
        stderr: stderr.to_owned(),
    }
}

pub fn unwrap_findings(outcome: ToolOutcome) -> Vec<Finding> {
    let ToolOutcome::Findings(findings) = outcome else {
        panic!("expected findings, got {outcome:?}");
    };
    findings
}

pub fn unwrap_scoped_findings(outcome: ToolOutcome) -> Vec<Finding> {
    let ToolOutcome::ScopedFindings(findings) = outcome else {
        panic!("expected scoped findings, got {outcome:?}");
    };
    findings
}

pub fn args_of(spec: &CommandSpec) -> Vec<String> {
    spec.args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

pub fn assert_env_error(outcome: ToolOutcome, expected_tool: &str, needle: &str) {
    assert!(
        matches!(
            outcome,
            ToolOutcome::EnvironmentError { ref tool, ref message }
                if tool == expected_tool && message.contains(needle)
        ),
        "expected env error for '{expected_tool}' containing '{needle}', got {outcome:?}"
    );
}

pub fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, content).expect("write fixture file");
}

pub fn whole_file_scope(paths: &[&str]) -> DiffScope {
    let mut scope = DiffScope::new();
    for path in paths {
        scope.insert(*path, FileDiff::WholeFile).expect("insert");
    }
    scope
}
