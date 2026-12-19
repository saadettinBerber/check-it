use std::ffi::OsString;

use check_it_platform::{CommandRunner, CommandSpec, PlatformError, SystemCommandRunner, TargetOs};

fn assert_send_sync<T: Send + Sync>() {}

fn assert_object_safe(_runner: &dyn CommandRunner) {}

#[test]
fn maps_missing_executable_to_spawn_not_found() {
    let runner = SystemCommandRunner;
    let missing = "check-it-definitely-missing-binary-9f31c2";
    let spec = CommandSpec::new(missing);

    let err = runner.run(&spec);

    assert!(matches!(
        err,
        Err(PlatformError::SpawnNotFound { program }) if program == missing
    ));
}

#[test]
fn builds_shell_spec_for_unix_and_windows() {
    let linux = CommandSpec::shell_for_os(TargetOs::Linux, "echo hi");
    let mac = CommandSpec::shell_for_os(TargetOs::MacOs, "echo hi");
    let win = CommandSpec::shell_for_os(TargetOs::Windows, "echo hi");

    assert_eq!(linux.program, OsString::from("sh"));
    assert_eq!(
        linux.args,
        vec![OsString::from("-c"), OsString::from("echo hi")]
    );
    assert_eq!(mac.program, OsString::from("sh"));
    assert_eq!(
        mac.args,
        vec![OsString::from("-c"), OsString::from("echo hi")]
    );
    assert_eq!(win.program, OsString::from("cmd"));
    assert_eq!(
        win.args,
        vec![OsString::from("/C"), OsString::from("echo hi")]
    );
}

#[test]
fn passes_env_vars_per_process_without_mutating_parent_env() -> Result<(), PlatformError> {
    let key = "CHECK_IT_TEST_CHILD_ENV_ONLY";
    let script = if cfg!(windows) {
        format!("echo %{key}%")
    } else {
        format!("printf '%s' \"${key}\"")
    };
    let spec = CommandSpec::shell(&script).env(key, "isolated-value");
    let output = SystemCommandRunner.run(&spec)?;

    assert_eq!(output.exit_code, 0);
    assert_eq!(output.stdout.trim(), "isolated-value");
    assert_eq!(std::env::var_os(key), None);
    Ok(())
}

#[test]
fn command_runner_is_send_and_sync() {
    assert_send_sync::<SystemCommandRunner>();
    let runner = SystemCommandRunner;
    assert_object_safe(&runner);
}
