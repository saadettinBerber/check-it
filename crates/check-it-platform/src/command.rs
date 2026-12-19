//! Process execution boundary with isolated environments and deadlock-free piping.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread::JoinHandle;

use crate::{TargetOs, augmented_path_env, default_search_dirs};

/// Declarative specification of a process invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    pub program: OsString,
    pub args: Vec<OsString>,
    pub cwd: Option<PathBuf>,
    pub env: BTreeMap<OsString, OsString>,
}

impl CommandSpec {
    /// Creates a new specification targeting `program`.
    pub fn new(program: impl Into<OsString>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            cwd: None,
            env: BTreeMap::new(),
        }
    }

    /// Appends a single argument.
    pub fn arg(mut self, arg: impl Into<OsString>) -> Self {
        self.args.push(arg.into());
        self
    }

    /// Appends multiple arguments in order.
    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    /// Sets the working directory for the spawned process.
    pub fn current_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.cwd = Some(dir.into());
        self
    }

    /// Inserts an environment variable scoped strictly to the spawned process.
    pub fn env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }

    /// Builds a shell invocation (`sh -c` on Unix, `cmd /C` on Windows) for `os`.
    pub fn shell_for_os(os: TargetOs, script: &str) -> Self {
        match os {
            TargetOs::Windows => Self::new("cmd").args(["/C", script]),
            TargetOs::MacOs | TargetOs::Linux => Self::new("sh").args(["-c", script]),
        }
    }

    /// Builds a shell invocation for the current operating system.
    pub fn shell(script: &str) -> Self {
        Self::shell_for_os(TargetOs::current(), script)
    }
}

/// Captured exit code and UTF-8 lossy output streams of a finished process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Errors produced by the platform execution boundary.
#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error("executable not found: {program}")]
    SpawnNotFound { program: String },
    #[error("failed to run {program}: {message}")]
    SpawnFailed { program: String, message: String },
    #[error("process terminated by signal: {program}")]
    TerminatedBySignal { program: String },
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Port for executing external commands so core adapters remain testable.
pub trait CommandRunner: Send + Sync {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, PlatformError>;
}

/// Default `CommandRunner` backed by `std::process::Command`.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemCommandRunner;

impl CommandRunner for SystemCommandRunner {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, PlatformError> {
        let program = spec.program.to_string_lossy().into_owned();
        let mut child = spawn_command(spec, &program)?;
        let stdout_reader = spawn_pipe_reader(child.stdout.take());
        let stderr_reader = spawn_pipe_reader(child.stderr.take());
        let stdout = join_pipe_reader(stdout_reader, &program)?;
        let stderr = join_pipe_reader(stderr_reader, &program)?;
        let exit_code = wait_exit_code(&mut child, &program)?;
        Ok(CommandOutput {
            exit_code,
            stdout,
            stderr,
        })
    }
}

fn spawn_command(spec: &CommandSpec, program: &str) -> Result<Child, PlatformError> {
    build_command(spec)
        .spawn()
        .map_err(|err| map_spawn_error(err, program))
}

fn build_command(spec: &CommandSpec) -> Command {
    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args);
    apply_cwd(&mut cmd, spec);
    apply_path(&mut cmd, spec);
    cmd.envs(&spec.env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

fn apply_cwd(cmd: &mut Command, spec: &CommandSpec) {
    if let Some(cwd) = &spec.cwd {
        cmd.current_dir(cwd);
    }
}

fn apply_path(cmd: &mut Command, spec: &CommandSpec) {
    if spec_overrides_path(&spec.env) {
        return;
    }
    if let Some(augmented) = augmented_path_env(&default_search_dirs(TargetOs::current())) {
        cmd.env("PATH", augmented);
    }
}

fn spec_overrides_path(env: &BTreeMap<OsString, OsString>) -> bool {
    env.keys()
        .any(|key| key.to_string_lossy().eq_ignore_ascii_case("PATH"))
}

fn map_spawn_error(err: std::io::Error, program: &str) -> PlatformError {
    if err.kind() == std::io::ErrorKind::NotFound {
        return PlatformError::SpawnNotFound {
            program: program.to_owned(),
        };
    }
    PlatformError::SpawnFailed {
        program: program.to_owned(),
        message: err.to_string(),
    }
}

fn spawn_pipe_reader<R: Read + Send + 'static>(
    pipe: Option<R>,
) -> JoinHandle<std::io::Result<String>> {
    std::thread::spawn(move || read_pipe_lossy(pipe))
}

fn read_pipe_lossy<R: Read>(pipe: Option<R>) -> std::io::Result<String> {
    let Some(mut reader) = pipe else {
        return Ok(String::new());
    };
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn join_pipe_reader(
    handle: JoinHandle<std::io::Result<String>>,
    program: &str,
) -> Result<String, PlatformError> {
    handle
        .join()
        .map_err(|_| PlatformError::SpawnFailed {
            program: program.to_owned(),
            message: "output reader thread panicked".to_owned(),
        })?
        .map_err(PlatformError::Io)
}

fn wait_exit_code(child: &mut Child, program: &str) -> Result<i32, PlatformError> {
    let status = child.wait()?;
    status
        .code()
        .ok_or_else(|| PlatformError::TerminatedBySignal {
            program: program.to_owned(),
        })
}
