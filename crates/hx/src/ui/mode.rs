//! What a destructive command does after its listing.

use std::io::{self, IsTerminal};

/// What happens after the listing.
#[derive(Debug, PartialEq, Eq)]
pub enum Mode {
    DryRun,
    DeleteAll,
    Interactive,
}

/// The mode table every destructive command follows. `Err` is a usage error
/// message.
pub fn resolve_mode(
    dry_run: bool,
    yes: bool,
    json: bool,
    all_terminals: bool,
) -> Result<Mode, &'static str> {
    if dry_run {
        Ok(Mode::DryRun)
    } else if yes {
        Ok(Mode::DeleteAll)
    } else if json {
        Err("--json requires --dry-run or --yes")
    } else if all_terminals {
        Ok(Mode::Interactive)
    } else {
        Err("not running in a terminal: pass --dry-run to list or --yes to delete without asking")
    }
}

/// hx prompts only when stdin, stdout and stderr are all terminals.
pub fn all_terminals() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal() && io::stderr().is_terminal()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dry_run_mode() {
        for terminal in [false, true] {
            for json in [false, true] {
                assert_eq!(resolve_mode(true, false, json, terminal), Ok(Mode::DryRun));
            }
        }
    }

    #[test]
    fn yes_mode() {
        for terminal in [false, true] {
            for json in [false, true] {
                assert_eq!(
                    resolve_mode(false, true, json, terminal),
                    Ok(Mode::DeleteAll)
                );
            }
        }
    }

    #[test]
    fn terminal_without_flags_is_interactive() {
        assert_eq!(
            resolve_mode(false, false, false, true),
            Ok(Mode::Interactive)
        );
    }

    #[test]
    fn no_terminal_without_flags_is_usage_error() {
        let message = resolve_mode(false, false, false, false).unwrap_err();
        assert!(
            message.starts_with("not running in a terminal"),
            "{message}"
        );
    }

    #[test]
    fn json_without_mode_flag_is_usage_error() {
        for terminal in [false, true] {
            assert_eq!(
                resolve_mode(false, false, true, terminal),
                Err("--json requires --dry-run or --yes")
            );
        }
    }
}
