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
