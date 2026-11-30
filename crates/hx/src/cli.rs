//! Command-line definitions.

use std::path::PathBuf;
use std::time::Duration;

use clap::{Args, CommandFactory, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "hx",
    version,
    about = "Hyper eXperience: automation for routine developer-environment tasks",
    arg_required_else_help = true,
    after_help = "AI agents: run `hx --agents-help` for the machine-oriented reference."
)]
pub struct Cli {
    /// Print the changelog entry for this version and exit
    #[arg(long, conflicts_with = "full_changelog")]
    pub changelog: bool,

    /// Print the complete changelog and exit
    #[arg(long)]
    pub full_changelog: bool,

    /// Print the reference written for AI agents (Markdown) and exit
    #[arg(long, global = true)]
    pub agents_help: bool,

    /// Config file [default: $XDG_CONFIG_HOME/hx/config.toml or ~/.config/hx/config.toml]
    #[arg(long, global = true, env = "HX_CONFIG", value_name = "FILE")]
    pub config: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Find and delete regenerable build and dependency directories
    Clean(CleanArgs),
}

#[derive(Debug, Args)]
#[command(after_help = "\
Examples:
  hx clean                      scan the current directory, then ask
  hx clean ~/sources            scan another directory
  hx clean --older-than 90d     only projects untouched for 90 days
  hx clean --dry-run            list only, delete nothing

A directory is offered only if a marker file confirms what it is (for
example Cargo.toml next to target) and git tracks nothing inside it.
Deletion is permanent.")]
pub struct CleanArgs {
    /// Directories to scan [default: current directory]
    #[arg(value_name = "PATH")]
    pub paths: Vec<PathBuf>,

    /// Only projects not modified for at least AGE: a number and d, w, m or y (30d, 8w, 6m, 1y)
    #[arg(long, value_name = "AGE", value_parser = parse_age_arg)]
    pub older_than: Option<Duration>,

    /// List what would be deleted and delete nothing
    #[arg(short = 'n', long, conflicts_with = "yes")]
    pub dry_run: bool,

    /// Delete everything listed without asking
    #[arg(short = 'y', long)]
    pub yes: bool,

    /// Print one JSON report on stdout (requires --dry-run or --yes)
    #[arg(long)]
    pub json: bool,

    /// Also search inside hidden directories (names starting with a dot)
    #[arg(long)]
    pub hidden: bool,
}

fn parse_age_arg(text: &str) -> Result<Duration, String> {
    hx_core::human::parse_age(text).map_err(|err| err.to_string())
}

/// Reports an invalid combination of arguments the way clap does and exits
/// with code 2.
pub fn usage_error(message: &str) -> ! {
    Cli::command()
        .error(clap::error::ErrorKind::MissingRequiredArgument, message)
        .exit()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clap_definition_is_valid() {
        Cli::command().debug_assert();
    }
}
