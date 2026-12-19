//! CLI composition root for check-it.

pub mod cli;
pub mod doctor_cmd;
pub mod log_store;
pub mod pipeline;
pub mod preflight;
pub mod render;

use std::ffi::OsString;
use std::io::Write;
use std::process::ExitCode;

use crate::cli::parse_args;
use crate::pipeline::execute_request;

/// Runs `check-it` using process arguments and standard I/O streams.
pub fn run() -> ExitCode {
    run_with_args(std::env::args_os())
}

/// Runs `check-it` with explicit arguments, writing strictly separated streams.
pub fn run_with_args<I, T>(args: I) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let request = match parse_args(args) {
        Ok(req) => req,
        Err(err) => return handle_clap_error(err),
    };
    let output = execute_request(&request);
    if write_stream(&mut std::io::stdout().lock(), &output.stdout).is_err()
        || write_stream(&mut std::io::stderr().lock(), &output.stderr).is_err()
    {
        return ExitCode::from(2);
    }
    ExitCode::from(output.exit_code)
}

fn handle_clap_error(err: clap::Error) -> ExitCode {
    if err.print().is_err() {
        return ExitCode::from(2);
    }
    let code = u8::try_from(err.exit_code()).unwrap_or(2);
    ExitCode::from(code)
}

fn write_stream(writer: &mut impl Write, text: &str) -> std::io::Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    writer.write_all(text.as_bytes())
}
