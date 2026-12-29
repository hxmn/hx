//! `hx mac-clean`: lists leftovers and stale files and deletes the confirmed
//! ones.

mod dirs;
mod render;
mod report;

use std::fs;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, SystemTime};

use anyhow::Context;
use hx_mac_clean::{Item, ItemKind, Scan, ScanOptions, find_apps, scan};

use crate::cli::{MacCleanArgs, usage_error};
use crate::config::Config;
use crate::ui::listing::choose_rows;
use crate::ui::mode::{RunMode, is_interactive, resolve_run_mode};
use crate::ui::output::{Output, exit_code, print_json};
use crate::ui::prompt::Wording;
use crate::ui::text::{RenderContext, error_chain, plural};
use dirs::{DirInputs, MacCleanDirs};
use report::{Outcome, Report, ReportInput};

const WORDING: Wording = Wording {
    verb: "Delete",
    one: "item",
    many: "items",
    pick: "Select items to delete",
};

pub fn run(args: &MacCleanArgs, config: &Config) -> anyhow::Result<ExitCode> {
    let mode = resolve_run_mode(args.dry_run, args.yes, args.json, is_interactive())
        .unwrap_or_else(|message| usage_error(message));
    let MacCleanDirs { home, app_dirs } = dirs::resolve_dirs(DirInputs {
        is_macos: cfg!(target_os = "macos"),
        home: args.home.as_deref(),
        app_dirs: &args.app_dirs,
        env_home: std::env::var_os("HOME").map(PathBuf::from),
        config_app_dirs: &config.mac_clean.app_dirs,
    })
    .unwrap_or_else(|message| usage_error(message));
    let output = Output::new(args.json);
    let kinds = searched_kinds(&args.kinds, config.mac_clean.enabled_kinds()?);
    let home = check_home(&home)?;
    check_app_dirs(&args.app_dirs)?;

    let progress = output.start_spinner("Looking for installed apps…".to_string());
    let apps = find_apps(&app_dirs);
    progress.set_message("Scanning the home directory…");
    let now = SystemTime::now();
    let found = scan(
        &home,
        &apps,
        &ScanOptions {
            kinds: &kinds,
            min_age: args.older_than,
            min_size: args.min_size,
            now,
            ignore: &config.mac_clean.ignore,
        },
    );
    progress.finish_and_clear();

    let cx = RenderContext {
        now,
        current_dir: None,
        home: Some(&home),
    };
    let wanted_leftovers = kinds.contains(&ItemKind::Leftover);
    let notes = scan_notes(&found, wanted_leftovers, &app_dirs, args.older_than, &cx);

    let items = &found.items;
    let table = render::table(items, &cx);
    if output.human {
        if items.is_empty() {
            println!("Nothing to clean.");
            print_notes(&notes);
            return Ok(ExitCode::SUCCESS);
        }
        let total: u64 = items.iter().map(|item| item.size_bytes).sum();
        table.print(&render::found_line(items.len(), total));
        print_notes(&notes);
    }

    let sizes: Vec<u64> = items.iter().map(|item| item.size_bytes).collect();
    let selected = match choose_rows(&mode, WORDING, &sizes, &table.rows, "Nothing deleted.")? {
        ControlFlow::Continue(selected) => selected,
        ControlFlow::Break(code) => return Ok(code),
    };
    let outcomes = delete_selected(&home, items, &selected, output, &cx);

    let report = Report::new(&ReportInput {
        dry_run: mode == RunMode::DryRun,
        home: &home,
        app_dirs: &app_dirs,
        apps_found: apps.bundle_count(),
        kinds: &kinds,
        leftovers_searched: found.leftovers_searched,
        items,
        outcomes: &outcomes,
        warnings: &found.warnings,
        fresh_leftovers: found.fresh_leftovers,
        now,
    });
    let summary = &report.summary;
    if !output.human {
        print_json(&report)?;
    } else if mode == RunMode::DryRun {
        println!("Dry run: nothing deleted.");
    } else {
        println!(
            "{}",
            render::deleted_line(summary.deleted, summary.deleted_bytes, summary.failed)
        );
    }
    Ok(exit_code(summary.failed))
}

fn check_home(home: &Path) -> anyhow::Result<PathBuf> {
    let home = fs::canonicalize(home).with_context(|| format!("cannot scan {}", home.display()))?;
    if !home.join("Library").is_dir() {
        anyhow::bail!(
            "cannot scan {}: it has no Library directory, so it is not a macOS home directory",
            home.display()
        );
    }
    Ok(home)
}

// A mistyped one would make installed apps look uninstalled: docs/adrs/ADR-0007-mac-clean-deletion-scope-and-interaction.md
fn check_app_dirs(dirs: &[PathBuf]) -> anyhow::Result<()> {
    for dir in dirs {
        fs::read_dir(dir)
            .with_context(|| format!("cannot read app directory {}", dir.display()))?;
    }
    Ok(())
}

fn delete_selected(
    home: &Path,
    items: &[Item],
    selected: &[usize],
    output: Output,
    cx: &RenderContext,
) -> Vec<Outcome> {
    let mut outcomes = vec![Outcome::WouldDelete; items.len()];
    let progress = output.start_spinner(String::new());
    for (done, &index) in selected.iter().enumerate() {
        let (Some(item), Some(outcome)) = (items.get(index), outcomes.get_mut(index)) else {
            continue;
        };
        let shown = cx.path(&item.path);
        progress.set_message(format!("Deleting {}/{}: {shown}", done + 1, selected.len()));
        *outcome = match hx_mac_clean::delete(home, &item.path) {
            Ok(()) => Outcome::Deleted,
            Err(err) => {
                let reason = error_chain(&err);
                output.print_row_error(&progress, &format!("cannot delete {shown}: {reason}"));
                Outcome::Failed(reason)
            }
        };
    }
    progress.finish_and_clear();
    outcomes
}

fn searched_kinds(named: &[ItemKind], enabled: Vec<ItemKind>) -> Vec<ItemKind> {
    let mut kinds = if named.is_empty() {
        enabled
    } else {
        named.to_vec()
    };
    kinds.sort();
    kinds.dedup();
    kinds
}

fn scan_notes(
    found: &Scan,
    wanted_leftovers: bool,
    app_dirs: &[PathBuf],
    min_age: Duration,
    cx: &RenderContext,
) -> Vec<String> {
    let mut lines = Vec::new();
    if wanted_leftovers && !found.leftovers_searched {
        let dirs: Vec<String> = app_dirs.iter().map(|dir| cx.path(dir)).collect();
        lines.push(format!(
            "warning: no apps found in {}; leftovers of uninstalled apps were not searched",
            dirs.join(", ")
        ));
    }
    if found.fresh_leftovers > 0 {
        lines.push(format!(
            "note: held back {}: files of the same vendor changed in the last {} days \
             (--older-than 0d lists them)",
            plural(found.fresh_leftovers, "leftover", "leftovers"),
            min_age.as_secs() / 86_400
        ));
    }
    if !found.warnings.is_empty() {
        lines.push(format!(
            "warning: left out {} that could not be read; \
             on macOS the terminal may need Full Disk Access",
            render::item_count(found.warnings.len())
        ));
    }
    lines
}

fn print_notes(notes: &[String]) {
    for note in notes {
        eprintln!("{note}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hx_mac_clean::Warning;

    #[test]
    fn named_kinds_replace_the_enabled_ones() {
        let enabled = vec![ItemKind::Leftover, ItemKind::Cache];
        assert_eq!(searched_kinds(&[], enabled.clone()), enabled);
        assert_eq!(
            searched_kinds(
                &[ItemKind::Installer, ItemKind::Log, ItemKind::Installer],
                enabled
            ),
            [ItemKind::Log, ItemKind::Installer]
        );
        assert_eq!(searched_kinds(&[], Vec::new()), []);
    }

    fn context(home: &Path) -> RenderContext<'_> {
        RenderContext {
            now: SystemTime::now(),
            current_dir: None,
            home: Some(home),
        }
    }

    #[test]
    fn a_clean_scan_has_no_notes() {
        let found = Scan {
            leftovers_searched: true,
            ..Default::default()
        };
        let cx = context(Path::new("/Users/u"));
        let day = Duration::from_hours(24);
        assert_eq!(
            scan_notes(&found, true, &[], 30 * day, &cx),
            Vec::<String>::new()
        );
        let found = Scan::default();
        assert_eq!(
            scan_notes(&found, false, &[], 30 * day, &cx),
            Vec::<String>::new()
        );
    }

    #[test]
    fn notes_count_what_was_left_out() {
        let found = Scan {
            items: Vec::new(),
            warnings: vec![Warning {
                path: PathBuf::from("/Users/u/Library/Containers"),
                message: "Operation not permitted (os error 1)".into(),
            }],
            fresh_leftovers: 1,
            leftovers_searched: false,
        };
        let app_dirs = [
            PathBuf::from("/Applications"),
            PathBuf::from("/Users/u/Applications"),
        ];
        let cx = context(Path::new("/Users/u"));
        let lines = scan_notes(&found, true, &app_dirs, Duration::from_hours(14 * 24), &cx);
        assert_eq!(
            lines,
            [
                "warning: no apps found in /Applications, ~/Applications; \
                 leftovers of uninstalled apps were not searched",
                "note: held back 1 leftover: files of the same vendor changed in the last 14 days \
                 (--older-than 0d lists them)",
                "warning: left out 1 item that could not be read; \
                 on macOS the terminal may need Full Disk Access",
            ]
        );
    }
}
