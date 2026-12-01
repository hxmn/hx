//! Command-line definitions.

use std::path::PathBuf;
use std::time::Duration;

use clap::{Args, CommandFactory, Parser, Subcommand};
use hx_dedup::Mode;
use hx_mac_clean::Kind;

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
    /// Find and delete leftovers of uninstalled apps and stale files in a macOS home directory
    #[command(name = "mac-clean")]
    MacClean(MacCleanArgs),
    /// Delete files whose content already exists in another directory, or replace them with links
    Dedup(DedupArgs),
    /// Print a shell completion script on stdout
    Completion(CompletionArgs),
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

#[derive(Debug, Args)]
#[command(after_help = "\
Examples:
  hx mac-clean                                  scan your home directory, then ask
  hx mac-clean --dry-run                        list only, delete nothing
  hx mac-clean --kind cache,xcode               only stale caches and Xcode files
  hx mac-clean --kind leftover --older-than 0d  leftovers of apps removed recently

Kinds: leftover (data of apps that are no longer installed), cache, log,
xcode (build output and device support files), installer (.dmg and .pkg
files in Downloads). Leftovers are found by a rule of thumb: read the list
before you confirm. Deletion is permanent.")]
pub struct MacCleanArgs {
    /// Only these kinds, separated by commas: leftover, cache, log, xcode, installer [default: all]
    #[arg(long = "kind", value_name = "KIND", value_delimiter = ',', value_parser = parse_kind_arg)]
    pub kinds: Vec<Kind>,

    /// Only items not modified for at least AGE: a number and d, w, m or y (30d, 8w, 6m, 1y)
    #[arg(long, value_name = "AGE", default_value = "30d", value_parser = parse_age_arg)]
    pub older_than: Duration,

    /// Smallest cache, log, Xcode or installer item to list: bytes, or a number and K, M or G
    #[arg(long, value_name = "SIZE", default_value = "1M", value_parser = parse_size_arg)]
    pub min_size: u64,

    /// Scan DIR instead of your home directory (needs --apps)
    #[arg(long, value_name = "DIR", requires = "apps")]
    pub home: Option<PathBuf>,

    /// Look for installed apps in DIR instead of /Applications and ~/Applications (repeatable)
    #[arg(long, value_name = "DIR")]
    pub apps: Vec<PathBuf>,

    /// List what would be deleted and delete nothing
    #[arg(short = 'n', long, conflicts_with = "yes")]
    pub dry_run: bool,

    /// Delete everything listed without asking
    #[arg(short = 'y', long)]
    pub yes: bool,

    /// Print one JSON report on stdout (requires --dry-run or --yes)
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
#[command(after_help = "\
Examples:
  hx dedup                                    ask for both directories, then ask
  hx dedup --duplicates ~/import --originals ~/Pictures --dry-run
  hx dedup --duplicates ~/import --originals ~/Pictures --mode hardlink

A file below --duplicates is a duplicate when a file with exactly the same
content exists anywhere below --originals; names do not matter. Every file
is compared byte for byte right before it is changed. Hashes are cached in
$XDG_CACHE_HOME/hx or ~/.cache/hx. Deletion is permanent.")]
pub struct DedupArgs {
    /// Directory to remove duplicates from [asked for when missing]
    #[arg(long, value_name = "DIR")]
    pub duplicates: Option<PathBuf>,

    /// Directory with the files to keep; repeatable [asked for when missing]
    #[arg(long, value_name = "DIR")]
    pub originals: Vec<PathBuf>,

    /// What happens to a duplicate: delete, symlink or hardlink (a link to its original)
    #[arg(long, value_name = "MODE", default_value = "delete", value_parser = parse_mode_arg)]
    pub mode: Mode,

    /// Smallest file to compare: bytes, or a number and K, M or G
    #[arg(long, value_name = "SIZE", default_value = "1", value_parser = parse_size_arg)]
    pub min_size: u64,

    /// Also compare hidden files and files in hidden directories (names starting with a dot)
    #[arg(long)]
    pub hidden: bool,

    /// List what would be done and change nothing
    #[arg(short = 'n', long, conflicts_with = "yes")]
    pub dry_run: bool,

    /// Act on everything listed without asking
    #[arg(short = 'y', long)]
    pub yes: bool,

    /// Print one JSON report on stdout (requires --dry-run or --yes)
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
#[command(after_help = "\
Examples:
  hx completion bash > ~/.local/share/bash-completion/completions/hx
  hx completion zsh > ~/.zfunc/_hx        (a directory on your $fpath)
  hx completion fish > ~/.config/fish/completions/hx.fish")]
pub struct CompletionArgs {
    /// Shell to complete for: bash, zsh, fish, elvish or powershell
    #[arg(value_name = "SHELL")]
    pub shell: clap_complete::Shell,
}

fn parse_age_arg(text: &str) -> Result<Duration, String> {
    hx_core::human::parse_age(text).map_err(|err| err.to_string())
}

fn parse_size_arg(text: &str) -> Result<u64, String> {
    hx_core::human::parse_size(text).map_err(|err| err.to_string())
}

fn parse_kind_arg(text: &str) -> Result<Kind, String> {
    Kind::from_name(text)
        .ok_or_else(|| format!("unknown kind \"{text}\": expected one of {}", Kind::names()))
}

fn parse_mode_arg(text: &str) -> Result<Mode, String> {
    Mode::from_name(text)
        .ok_or_else(|| format!("unknown mode \"{text}\": expected one of {}", Mode::names()))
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
