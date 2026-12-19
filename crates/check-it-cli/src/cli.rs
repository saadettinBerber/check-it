//! Command-line argument parsing via `clap` derive.

use std::num::NonZeroUsize;
use std::path::PathBuf;

use check_it_core::{FormatMode, OutputMode, ScopeMode};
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
    pub format_mode: FormatMode,
    pub max_body: Option<NonZeroUsize>,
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
    /// Apply formatters before recomputing diff scope and running checks.
    #[arg(long, global = true)]
    format: bool,
    /// Override the maximum statement count per method body for Checkstyle.
    #[arg(long, global = true, value_name = "STATEMENTS")]
    max_body: Option<NonZeroUsize>,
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

    fn format_mode(&self) -> FormatMode {
        if self.format {
            FormatMode::Apply
        } else {
            FormatMode::CheckOnly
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
    let format_mode = raw.flags.format_mode();
    CliRequest {
        flow_name,
        scope_mode,
        since: raw.flags.since.unwrap_or_else(|| DEFAULT_SINCE.to_owned()),
        output_mode,
        format_mode,
        max_body: raw.flags.max_body,
        config_dir: raw.flags.config_dir,
        cwd: raw.flags.cwd,
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;

    use check_it_core::{FormatMode, OutputMode, ScopeMode};

    use super::parse_args;

    #[test]
    fn defaults_bare_invocation_to_check_flow() {
        let req = parse_args(["check-it"]).expect("bare invocation parses");
        assert_eq!(req.flow_name, "check");
        assert_eq!(req.scope_mode, ScopeMode::ChangedLines);
        assert_eq!(req.since, "HEAD");
        assert_eq!(req.output_mode, OutputMode::Default);
        assert_eq!(req.format_mode, FormatMode::CheckOnly);
        assert_eq!(req.max_body, None);
    }

    #[test]
    fn parses_format_and_max_body_flags() {
        let top = parse_args(["check-it", "--format", "--max-body", "12"]).expect("top-level");
        assert_eq!(top.format_mode, FormatMode::Apply);
        assert_eq!(top.max_body, NonZeroUsize::new(12));

        let sub =
            parse_args(["check-it", "check", "--format", "--max-body", "8"]).expect("subcommand");
        assert_eq!(sub.flow_name, "check");
        assert_eq!(sub.format_mode, FormatMode::Apply);
        assert_eq!(sub.max_body, NonZeroUsize::new(8));
    }

    #[test]
    fn rejects_zero_max_body_with_exit_code_two() {
        let zero = parse_args(["check-it", "--max-body", "0"]).expect_err("zero fails");
        assert_eq!(zero.exit_code(), 2);

        let neg = parse_args(["check-it", "--max-body", "-1"]).expect_err("negative fails");
        assert_eq!(neg.exit_code(), 2);
    }

    #[test]
    fn rejects_unknown_flag_with_exit_code_two() {
        let err = parse_args(["check-it", "--unknown"]).expect_err("unknown flag fails");
        assert_eq!(err.exit_code(), 2);
    }

    #[test]
    fn parses_final_with_optional_base_branch() {
        let bare = parse_args(["check-it", "final"]).expect("bare final parses");
        assert_eq!(bare.flow_name, "final");
        assert_eq!(bare.scope_mode, ScopeMode::WholeFile);

        let with_base = parse_args(["check-it", "final", "origin/main"]).expect("final base");
        assert_eq!(with_base.flow_name, "final");
        assert_eq!(with_base.scope_mode, ScopeMode::WholeFile);
    }

    #[test]
    fn parses_doctor_with_install_and_all_flags() {
        let bare = parse_args(["check-it", "doctor"]).expect("bare doctor parses");
        assert_eq!(bare.flow_name, "doctor");

        let full =
            parse_args(["check-it", "doctor", "--install", "--all"]).expect("doctor flags parse");
        assert_eq!(full.flow_name, "doctor");
    }
}
