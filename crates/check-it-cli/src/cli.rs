//! Command-line argument parsing via `clap` derive.

use std::path::PathBuf;

use check_it_core::{OutputMode, ScopeMode};
use clap::{Args, Parser, Subcommand};

const DEFAULT_FLOW: &str = "check";
const DEFAULT_SINCE: &str = "HEAD";

/// Parsed command request passed to the execution pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliRequest {
    pub flow_name: String,
    pub scope_mode: ScopeMode,
    pub since: String,
    pub output_mode: OutputMode,
    pub config_dir: Option<PathBuf>,
    pub cwd: Option<PathBuf>,
}

#[derive(Debug, Parser)]
#[command(name = "check-it", about = "Unified layered code check orchestrator")]
struct RawCli {
    #[command(flatten)]
    flags: SharedFlags,
    #[command(subcommand)]
    command: Option<RawCommand>,
}

#[derive(Debug, Subcommand)]
enum RawCommand {
    /// Run the default diff-scoped check flow.
    Check,
    /// Run a named flow from configuration.
    Run(RunArgs),
}

#[derive(Debug, Args)]
struct RunArgs {
    /// Name of the flow to execute.
    flow: String,
}

#[derive(Debug, Clone, Args)]
struct SharedFlags {
    /// Inspect whole changed files instead of changed lines only.
    #[arg(long, global = true)]
    class: bool,
    /// Git revision to diff against (defaults to HEAD).
    #[arg(long, global = true, value_name = "REV")]
    since: Option<String>,
    /// Promote warnings to errors, print them to stdout, and skip warning logs.
    #[arg(long, global = true)]
    strict: bool,
    /// Override the global configuration directory.
    #[arg(long, global = true, value_name = "PATH")]
    config_dir: Option<PathBuf>,
    /// Override the working directory.
    #[arg(long, global = true, value_name = "PATH")]
    cwd: Option<PathBuf>,
}

impl SharedFlags {
    fn scope_mode(&self) -> ScopeMode {
        if self.class {
            ScopeMode::WholeFile
        } else {
            ScopeMode::ChangedLines
        }
    }

    fn output_mode(&self) -> OutputMode {
        if self.strict {
            OutputMode::Strict
        } else {
            OutputMode::Default
        }
    }
}

/// Parses raw process arguments into a typed `CliRequest`.
pub fn parse_args<I, T>(args: I) -> Result<CliRequest, clap::Error>
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    let parsed = RawCli::try_parse_from(args)?;
    Ok(into_request(parsed))
}

fn into_request(raw: RawCli) -> CliRequest {
    let flow_name = match raw.command {
        Some(RawCommand::Run(args)) => args.flow,
        Some(RawCommand::Check) | None => DEFAULT_FLOW.to_owned(),
    };
    let scope_mode = raw.flags.scope_mode();
    let output_mode = raw.flags.output_mode();
    CliRequest {
        flow_name,
        scope_mode,
        since: raw.flags.since.unwrap_or_else(|| DEFAULT_SINCE.to_owned()),
        output_mode,
        config_dir: raw.flags.config_dir,
        cwd: raw.flags.cwd,
    }
}

#[cfg(test)]
mod tests {
    use check_it_core::{OutputMode, ScopeMode};

    use super::parse_args;

    #[test]
    fn defaults_bare_invocation_to_check_flow() {
        let req = parse_args(["check-it"]).expect("bare invocation parses");
        assert_eq!(req.flow_name, "check");
        assert_eq!(req.scope_mode, ScopeMode::ChangedLines);
        assert_eq!(req.since, "HEAD");
        assert_eq!(req.output_mode, OutputMode::Default);
    }

    #[test]
    fn rejects_unknown_flag_with_exit_code_two() {
        let err = parse_args(["check-it", "--unknown"]).expect_err("unknown flag fails");
        assert_eq!(err.exit_code(), 2);
    }
}
