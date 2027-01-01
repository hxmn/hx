use std::net::IpAddr;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Context;
use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
use hx_clone::Profile;
use hx_core::human::{parse_age, parse_size};
use hx_dedup::Mode;
use hx_mac_clean::ItemKind;
use hx_shuttle::config::{parse_dead_after, parse_network};
use hx_shuttle::ssh::Destination;
use hx_transfer::Format;
use ipnet::Ipv4Net;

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
    #[expect(dead_code, reason = "main reads it before the rest is complete")]
    #[arg(long, global = true)]
    pub agents_help: bool,

    /// Config file [default: $XDG_CONFIG_HOME/hx/config.toml or ~/.config/hx/config.toml]
    #[expect(clippy::doc_markdown, reason = "clap prints this text as it is")]
    #[arg(long, global = true, env = "HX_CONFIG", value_name = "FILE")]
    pub config: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Find and delete regenerable build and dependency directories, or files with only zero bytes
    Clean(CleanArgs),
    /// Find and delete leftovers of uninstalled apps and stale files in a macOS home directory
    #[command(name = "mac-clean")]
    MacClean(MacCleanArgs),
    /// Delete files whose content already exists in the same or another directory, or replace them with links
    Dedup(DedupArgs),
    /// Copy files, into directories and names built from their date if you like
    #[command(after_help = "\
Examples:
  hx copy notes.txt ~/backup              like cp
  hx copy ~/project ~/backup              like cp -r, hidden files included
  hx copy --format-dir \"%YYYY/%YYYY-%MM\" ~/MyPhotos ~/SortedPhotos
  hx copy --format-filename \"%YYYY-%MM-%DD_%name\" ~/MyPhotos ~/Renamed
  hx copy --format-dir %YYYY ~/MyPhotos ~/SortedPhotos --dry-run

Tokens: %YYYY %YY %MM %DD (date), %HH %mm %ss (time), %name, %ext, and %% for
a percent sign. The date is when a photo or video was taken, else a date in
the file name, else the modification time. No file is ever overwritten: a
taken name gets a counter (IMG_1-1.jpg), and a file that is already there with
the same content is skipped.")]
    Copy(TransferArgs),
    /// Move files, into directories and names built from their date if you like
    #[command(after_help = "\
Examples:
  hx move draft.txt final.txt             like mv
  hx move ~/Downloads/album ~/Music       like mv, but merges existing directories
  hx move --format-dir \"%YYYY/%YYYY-%MM\" ~/Camera ~/Photos
  hx move --format-dir %YYYY ~/Photos ~/Photos     sort a directory in place
  hx move --format-dir %YYYY ~/Camera ~/Photos --dry-run

Tokens: %YYYY %YY %MM %DD (date), %HH %mm %ss (time), %name, %ext, and %% for
a percent sign. The date is when a photo or video was taken, else a date in
the file name, else the modification time. No file is ever overwritten: a
taken name gets a counter (IMG_1-1.jpg), and a file that is already there with
the same content is skipped and stays where it is.")]
    Move(TransferArgs),
    /// Fetch every git repository below a directory and fast-forward its current branch
    Pull(PullArgs),
    /// Clone every repository of a GitHub or GitLab profile, except those that are already there
    Clone(CloneArgs),
    /// Show everything about a disk: its layers, free space, drive and health
    #[command(name = "disk-info", visible_alias = "di")]
    DiskInfo(DiskInfoArgs),
    /// Send all TCP and DNS of this computer through an SSH server and block every other way out
    Shuttle(ShuttleArgs),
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
  hx clean --zero-bytes /mnt/x  files that a faulty drive left with only zeros

A directory is offered only if a marker file confirms what it is (for
example Cargo.toml next to target) and git tracks nothing inside it.
With --zero-bytes, files are offered instead: those that are not empty, have
only zero bytes and are not tracked by git. Unfinished downloads and new disk
images can look like that too: read the list before you confirm.
Deletion is permanent.")]
#[expect(clippy::struct_excessive_bools, reason = "each is a flag of its own")]
pub struct CleanArgs {
    /// Directories to scan [default: current directory]
    #[arg(value_name = "PATH")]
    pub paths: Vec<PathBuf>,

    /// Look for files with only zero bytes instead, as a faulty drive leaves them
    #[arg(long)]
    pub zero_bytes: bool,

    /// Only projects (or files) not modified for at least AGE: a number and d, w, m or y (30d, 8w, 6m, 1y)
    #[arg(long, value_name = "AGE", value_parser = parse_age)]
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

    /// Also search inside hidden directories (names starting with a dot) and, with --zero-bytes, list hidden files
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
    #[arg(long = "kind", value_name = "KIND", value_delimiter = ',', value_parser = parse_kind)]
    pub kinds: Vec<ItemKind>,

    /// Only items not modified for at least AGE: a number and d, w, m or y (30d, 8w, 6m, 1y)
    #[arg(long, value_name = "AGE", default_value = "30d", value_parser = parse_age)]
    pub older_than: Duration,

    /// Smallest cache, log, Xcode or installer item to list: bytes, or a number and K, M or G
    #[arg(long, value_name = "SIZE", default_value = "1M", value_parser = parse_size)]
    pub min_size: u64,

    /// Scan DIR instead of your home directory (needs --apps)
    #[arg(long, value_name = "DIR", requires = "app_dirs")]
    pub home: Option<PathBuf>,

    /// Look for installed apps in DIR instead of /Applications and ~/Applications (repeatable)
    #[arg(long = "apps", value_name = "DIR")]
    pub app_dirs: Vec<PathBuf>,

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
  hx dedup ~/Photos                           duplicates inside one directory
  hx dedup                                    ask for two directories, then ask
  hx dedup --duplicates ~/import --originals ~/Pictures --dry-run
  hx dedup --duplicates ~/import --originals ~/Pictures --mode hardlink

With DIR, files below it that have exactly the same content are duplicates of
each other. The one with the shortest path stays, then the oldest. Identical
files can be there on purpose: read the list before you confirm.

A file below --duplicates is a duplicate when a file with exactly the same
content exists anywhere below --originals; names do not matter. Every file
is compared byte for byte right before it is changed. Hashes are cached in
$XDG_CACHE_HOME/hx or ~/.cache/hx. Deletion is permanent.")]
#[expect(clippy::struct_excessive_bools, reason = "each is a flag of its own")]
pub struct DedupArgs {
    /// Remove duplicates inside this one directory; the shortest path stays, then the oldest file
    #[arg(value_name = "DIR", conflicts_with_all = ["duplicates", "originals"])]
    pub dir: Option<PathBuf>,

    /// Directory to remove duplicates from [asked for when missing]
    #[arg(long, value_name = "DIR")]
    pub duplicates: Option<PathBuf>,

    /// Directory with the files to keep; repeatable [asked for when missing]
    #[arg(long, value_name = "DIR")]
    pub originals: Vec<PathBuf>,

    /// What happens to a duplicate: delete, symlink or hardlink (a link to its original)
    #[arg(long, value_name = "MODE", default_value = "delete", value_parser = parse_mode)]
    pub mode: Mode,

    /// Smallest file to compare: bytes, or a number and K, M or G
    #[arg(long, value_name = "SIZE", default_value = "1", value_parser = parse_size)]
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
pub struct TransferArgs {
    /// Files and directories
    #[arg(value_name = "SRC", required = true)]
    pub sources: Vec<PathBuf>,

    /// Directory to put them in, or the new name. With a format always a directory
    #[arg(value_name = "DST")]
    pub destination: PathBuf,

    /// Put each file into a directory below DST, such as "%YYYY/%YYYY-%MM"
    #[arg(long, value_name = "FORMAT", value_parser = Format::parse_dir)]
    pub format_dir: Option<Format>,

    /// Rename each file, such as "%YYYY-%MM-%DD_%name"; the extension is kept
    #[arg(long, value_name = "FORMAT", value_parser = Format::parse_name)]
    pub format_filename: Option<Format>,

    /// With a format, also take hidden files. Without one they are always included
    #[arg(long)]
    pub hidden: bool,

    /// List where everything would go and change nothing
    #[arg(short = 'n', long)]
    pub dry_run: bool,

    /// Print one JSON report on stdout
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
#[command(after_help = "\
Examples:
  hx pull                       pull the repositories below the current directory
  hx pull ~/sources             search another directory
  hx pull --fetch-only          fetch, then list what could be pulled

Branches are only fast-forwarded: hx never merges, rebases or stashes. A
branch that diverged from its upstream is listed and left alone, and so is
one whose uncommitted changes are in the way. Git cannot ask for passwords
here: use an ssh agent or a credential helper.")]
pub struct PullArgs {
    /// Directories to search for repositories [default: current directory]
    #[arg(value_name = "PATH")]
    pub paths: Vec<PathBuf>,

    /// Fetch and list what could be pulled, but leave every branch and file as it is
    #[arg(long)]
    pub fetch_only: bool,

    /// Print one JSON report on stdout
    #[arg(long)]
    pub json: bool,

    /// Also search inside hidden directories (names starting with a dot)
    #[arg(long)]
    pub hidden: bool,
}

#[derive(Debug, Args)]
#[command(after_help = "\
Examples:
  hx clone https://github.com/octocat           into the current directory
  hx clone https://gitlab.com/octocat ~/code    into another directory
  hx clone https://git.example.com/octocat      from your own GitLab server
  hx clone https://github.com/octocat --ssh     with your ssh key

A repository that is already there is skipped and not changed; `hx pull`
updates it. Private repositories are found if you have logged in with gh or
glab, or with a token in GH_TOKEN, GITHUB_TOKEN or GITLAB_TOKEN. Git cannot
ask for passwords here.")]
pub struct CloneArgs {
    /// Link to a profile on GitHub, gitlab.com or your own GitLab server
    #[arg(value_name = "LINK")]
    pub profile: Profile,

    /// Directory to clone into, created if it is missing [default: current directory]
    #[arg(value_name = "DIR")]
    pub dir: Option<PathBuf>,

    /// Clone over SSH instead of HTTPS
    #[arg(long)]
    pub ssh: bool,

    /// Print one JSON report on stdout
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
#[command(after_help = "\
Examples:
  hx di                                    choose one of the drives of this computer
  hx disk-info /dev/nvme0n1                a whole drive
  hx disk-info /dev/mapper/my--vg-root     a volume, down to the drive it is on
  hx disk-info /dev/sda --no-sudo          only what you may see without root
  hx disk-info /dev/sda --allow-lite-test  also test it, in about 3 minutes
  hx disk-info /dev/sda --json             the same facts for a program

Nothing is ever written to the disk, also not by the tests, so they are safe
while it is in use. Do not use sudo: hx asks for it when it needs it. The
health of a drive is read with smartctl, from the package smartmontools.")]
#[expect(clippy::struct_excessive_bools, reason = "each is a flag of its own")]
pub struct DiskInfoArgs {
    /// A drive, partition or volume, such as /dev/sda or /dev/mapper/my--vg-root [asked for when missing]
    #[arg(value_name = "DEVICE")]
    pub device: Option<PathBuf>,

    /// Do not become root: show what you may see yourself
    #[arg(long)]
    pub no_sudo: bool,

    /// Also measure the read speed and run the short self-test of the drive: about 3 minutes
    #[arg(long)]
    pub allow_lite_test: bool,

    /// Also run the extended self-test, or read every byte if the drive has none: up to a day
    #[arg(long)]
    pub allow_full_test: bool,

    /// Print without colors
    #[arg(long)]
    pub no_color: bool,

    /// Print one JSON report on stdout (requires DEVICE)
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
#[command(after_help = "\
Examples:
  hx shuttle me@vps.example.com              no way out except through the server
  hx shuttle me@vps.example.com --lan        also allow the local network
  hx shuttle me@vps.example.com --dry-run    show the rules, change nothing
  hx shuttle --unlock                        undo what a crashed run left behind

Do not use sudo: hx asks for it when it needs it. UDP other than DNS, ICMP
and IPv6 are blocked. When the connection is lost, nothing is opened: the
machine stays offline until hx has reconnected or you quit it.")]
#[expect(clippy::struct_excessive_bools, reason = "each is a flag of its own")]
pub struct ShuttleArgs {
    /// SSH server, as for ssh, with an optional port [default: host in the config file]
    #[arg(value_name = "[USER@]HOST[:PORT]")]
    pub host: Option<Destination>,

    /// Allow the connected private networks
    #[arg(long)]
    pub lan: bool,

    /// Allow only this connected private network (repeatable)
    #[arg(short = 'x', long, value_name = "CIDR", value_parser = parse_network)]
    pub exclude: Vec<Ipv4Net>,

    /// Resolver that the server asks [default: the server's own]
    #[arg(long, value_name = "IP")]
    pub dns: Option<IpAddr>,

    /// Silence after which the connection counts as dead: a number and s or m [default: 15s]
    #[arg(long, value_name = "TIME", value_parser = parse_dead_after)]
    pub dead_after: Option<Duration>,

    /// Run CMD with sh when the connection dies
    #[arg(long, value_name = "CMD")]
    pub exec: Option<String>,

    /// Restore the network and exit when the connection dies
    #[arg(long)]
    pub restore: bool,

    /// hx binary to run on the server [default: this one, or a download of the same version]
    #[arg(long, value_name = "FILE")]
    pub server_binary: Option<PathBuf>,

    /// How traffic reaches the server
    #[arg(long, value_name = "WAY", value_enum, default_value_t)]
    pub transport: TransportArg,

    /// UDP port of the server for QUIC [default: a free one from 60001 to 60010]
    #[arg(long, value_name = "PORT", value_parser = clap::value_parser!(u16).range(1024..))]
    pub udp_port: Option<u16>,

    /// Print lines about what happens instead of showing the graph
    #[arg(long)]
    pub no_tui: bool,

    /// Print the packet filter rules, routes and DNS changes; change nothing
    #[arg(short = 'n', long)]
    pub dry_run: bool,

    /// Undo what a crashed run left behind
    #[arg(long, exclusive = true)]
    pub unlock: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum TransportArg {
    /// ssh, and QUIC next to it where that works and is not slower
    #[default]
    Auto,
    /// Only ssh
    Ssh,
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

fn parse_kind(text: &str) -> anyhow::Result<ItemKind> {
    let names = ItemKind::names();
    ItemKind::from_name(text)
        .with_context(|| format!("unknown kind \"{text}\": expected one of {names}"))
}

fn parse_mode(text: &str) -> anyhow::Result<Mode> {
    let names = Mode::names();
    Mode::from_name(text)
        .with_context(|| format!("unknown mode \"{text}\": expected one of {names}"))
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
