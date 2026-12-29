//! What a destructive command does after its listing.

use std::io::{self, IsTerminal};

/// What happens after the listing.
#[derive(Debug, PartialEq, Eq)]
pub enum RunMode {
    DryRun,
    DeleteAll,
    Interactive,
}

/// The run mode that the flags of a destructive command ask for. `Err` is a
/// usage error message.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "each is a flag of its own"
)]
pub fn resolve_run_mode(
    dry_run: bool,
    yes: bool,
    json: bool,
    interactive: bool,
) -> Result<RunMode, &'static str> {
    if dry_run {
        Ok(RunMode::DryRun)
    } else if yes {
        Ok(RunMode::DeleteAll)
    } else if json {
        Err("--json requires --dry-run or --yes")
    } else if interactive {
        Ok(RunMode::Interactive)
    } else {
        Err("not running in a terminal: pass --dry-run to list or --yes to delete without asking")
    }
}

/// hx prompts only when stdin, stdout and stderr are all terminals.
pub fn is_interactive() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal() && io::stderr().is_terminal()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dry_run_wins_over_everything() {
        for terminal in [false, true] {
            for json in [false, true] {
                assert_eq!(
                    resolve_run_mode(true, false, json, terminal),
                    Ok(RunMode::DryRun)
                );
            }
        }
    }

    #[test]
    fn yes_deletes_all_without_a_terminal() {
        for terminal in [false, true] {
            for json in [false, true] {
                assert_eq!(
                    resolve_run_mode(false, true, json, terminal),
                    Ok(RunMode::DeleteAll)
                );
            }
        }
    }

    #[test]
    fn terminal_without_flags_is_interactive() {
        assert_eq!(
            resolve_run_mode(false, false, false, true),
            Ok(RunMode::Interactive)
        );
    }

    #[test]
    fn no_terminal_without_flags_is_usage_error() {
        let message = resolve_run_mode(false, false, false, false).unwrap_err();
        assert!(
            message.starts_with("not running in a terminal"),
            "{message}"
        );
    }

    #[test]
    fn json_without_mode_flag_is_usage_error() {
        for terminal in [false, true] {
            assert_eq!(
                resolve_run_mode(false, false, true, terminal),
                Err("--json requires --dry-run or --yes")
            );
        }
    }
}
