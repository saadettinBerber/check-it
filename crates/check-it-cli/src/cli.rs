//! Command-line argument parsing via `clap` derive.

use std::num::NonZeroUsize;
use std::path::PathBuf;

use check_it_core::{FormatMode, OutputMode, ScopeMode};
use clap::{Args, Parser, Subcommand};

const DEFAULT_FLOW: &str = "check";
const FINAL_FLOW: &str = "final";
const DOCTOR_FLOW: &str = "doctor";
const DEFAULT_SINCE: &str = "HEAD";

/// Options parsed for the `doctor` subcommand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DoctorOptions {
    pub install: bool,
    pub check_all: bool,
}

/// Top-level command variant parsed from CLI arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliCommand {
    Flow,
    Doctor(DoctorOptions),
}

/// Parsed command request passed to the execution pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliRequest {
    pub command: CliCommand,
    pub flow_name: String,
    pub scope_mode: ScopeMode,
    pub since: Option<String>,
    pub base_branch: Option<String>,
    pub output_mode: OutputMode,
    pub format_mode: FormatMode,
    pub json: bool,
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
    /// Run the whole-file final flow against a merge base branch.
    Final(FinalArgs),
    /// Inspect required tools and managed JARs, optionally installing missing JARs.
    Doctor(DoctorArgs),
}

#[derive(Debug, Args)]
struct RunArgs {
    /// Name of the flow to execute.
    flow: String,
}

#[derive(Debug, Args)]
struct FinalArgs {
    /// Base branch to compute merge-base against (defaults to origin/HEAD, main, or master).
    base_branch: Option<String>,
}

#[derive(Debug, Args)]
struct DoctorArgs {
    /// Download and verify missing or corrupt managed JARs.
    #[arg(long)]
    install: bool,
    /// Check all embedded and configured steps and all managed JARs.
    #[arg(long)]
    all: bool,
}

#[derive(Debug, Clone, Args)]
struct SharedFlags {
    /// Inspect whole changed files instead of changed lines only.
    #[arg(long, global = true)]
    class: bool,
    /// Git revision to diff against (defaults to HEAD for check/run).
    #[arg(long, global = true, value_name = "REV")]
    since: Option<String>,
    /// Promote warnings to errors, print them to stdout, and skip warning logs.
    #[arg(long, global = true)]
    strict: bool,
    /// Apply formatters before recomputing diff scope and running checks.
    #[arg(long, global = true)]
    format: bool,
    /// Emit structured JSON output to stdout.
    #[arg(long, global = true)]
    json: bool,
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

struct CommandSelection {
    command: CliCommand,
    flow_name: String,
    scope_mode: ScopeMode,
    since: Option<String>,
    base_branch: Option<String>,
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
    let selected = select_command(raw.command, &raw.flags);
    CliRequest {
        command: selected.command,
        flow_name: selected.flow_name,
        scope_mode: selected.scope_mode,
        since: selected.since,
        base_branch: selected.base_branch,
        output_mode: raw.flags.output_mode(),
        format_mode: raw.flags.format_mode(),
        json: raw.flags.json,
        max_body: raw.flags.max_body,
        config_dir: raw.flags.config_dir,
        cwd: raw.flags.cwd,
    }
}

fn select_command(command: Option<RawCommand>, flags: &SharedFlags) -> CommandSelection {
    match command {
        Some(RawCommand::Final(args)) => final_selection(args, flags),
        Some(RawCommand::Doctor(args)) => doctor_selection(args, flags),
        Some(RawCommand::Run(args)) => flow_selection(args.flow, flags),
        Some(RawCommand::Check) | None => flow_selection(DEFAULT_FLOW.to_owned(), flags),
    }
}

fn flow_selection(flow_name: String, flags: &SharedFlags) -> CommandSelection {
    let since = flags
        .since
        .clone()
        .unwrap_or_else(|| DEFAULT_SINCE.to_owned());
    CommandSelection {
        command: CliCommand::Flow,
        flow_name,
        scope_mode: flags.scope_mode(),
        since: Some(since),
        base_branch: None,
    }
}

fn final_selection(args: FinalArgs, flags: &SharedFlags) -> CommandSelection {
    CommandSelection {
        command: CliCommand::Flow,
        flow_name: FINAL_FLOW.to_owned(),
        scope_mode: ScopeMode::WholeFile,
        since: flags.since.clone(),
        base_branch: args.base_branch,
    }
}

fn doctor_selection(args: DoctorArgs, flags: &SharedFlags) -> CommandSelection {
    let options = DoctorOptions {
        install: args.install,
        check_all: args.all,
    };
    CommandSelection {
        command: CliCommand::Doctor(options),
        flow_name: DOCTOR_FLOW.to_owned(),
        scope_mode: flags.scope_mode(),
        since: flags.since.clone(),
        base_branch: None,
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;

    use check_it_core::{FormatMode, OutputMode, ScopeMode};

    use super::{CliCommand, DoctorOptions, parse_args};

    #[test]
    fn defaults_bare_invocation_to_check_flow() {
        let req = parse_args(["check-it"]).expect("bare invocation parses");
        assert_eq!(req.command, CliCommand::Flow);
        assert_eq!(req.flow_name, "check");
        assert_eq!(req.scope_mode, ScopeMode::ChangedLines);
        assert_eq!(req.since.as_deref(), Some("HEAD"));
        assert_eq!(req.base_branch, None);
        assert_eq!(req.output_mode, OutputMode::Default);
        assert_eq!(req.format_mode, FormatMode::CheckOnly);
        assert!(!req.json);
        assert_eq!(req.max_body, None);
    }

    #[test]
    fn parses_json_flag_globally() {
        let top = parse_args(["check-it", "--json"]).expect("top-level --json");
        assert!(top.json);

        let sub = parse_args(["check-it", "check", "--json", "--strict"]).expect("subcommand");
        assert!(sub.json);
        assert_eq!(sub.output_mode, OutputMode::Strict);

        let final_cmd = parse_args(["check-it", "final", "--json"]).expect("final --json");
        assert!(final_cmd.json);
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
        assert_eq!(bare.command, CliCommand::Flow);
        assert_eq!(bare.flow_name, "final");
        assert_eq!(bare.scope_mode, ScopeMode::WholeFile);
        assert_eq!(bare.since, None);
        assert_eq!(bare.base_branch, None);

        let with_base = parse_args(["check-it", "final", "origin/main"]).expect("final base");
        assert_eq!(with_base.base_branch.as_deref(), Some("origin/main"));
        assert_eq!(with_base.scope_mode, ScopeMode::WholeFile);

        let with_since = parse_args(["check-it", "final", "--since", "HEAD~2"]).expect("since");
        assert_eq!(with_since.since.as_deref(), Some("HEAD~2"));
        assert_eq!(with_since.base_branch, None);
    }

    #[test]
    fn parses_doctor_with_install_and_all_flags() {
        let bare = parse_args(["check-it", "doctor"]).expect("bare doctor parses");
        assert_eq!(
            bare.command,
            CliCommand::Doctor(DoctorOptions {
                install: false,
                check_all: false,
            })
        );

        let full =
            parse_args(["check-it", "doctor", "--install", "--all"]).expect("doctor flags parse");
        assert_eq!(
            full.command,
            CliCommand::Doctor(DoctorOptions {
                install: true,
                check_all: true,
            })
        );
    }
}
