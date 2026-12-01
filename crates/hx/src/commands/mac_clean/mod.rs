//! `hx mac-clean`: the pipeline of plan US-02, section 4.2.

mod dirs;
mod render;
mod report;

use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, SystemTime};

use anyhow::Context;
use hx_mac_clean::{Kind, Scan, ScanOptions, discover_apps, scan};

use crate::cli::{MacCleanArgs, usage_error};
use crate::config::Config;
use crate::ui::mode::{Mode, all_terminals, resolve_mode};
use crate::ui::progress::spinner;
use crate::ui::prompt::{self, Selection, TerminalPrompter, Wording};
use crate::ui::text::{RenderContext, plural};
use dirs::{DirInputs, Dirs};
use report::{Outcome, Report, ReportInput};

/// The words of the questions `hx mac-clean` asks.
const WORDING: Wording = Wording {
    verb: "Delete",
    one: "item",
    many: "items",
    pick: "Select items to delete",
};

pub fn run(args: &MacCleanArgs, config: &Config) -> anyhow::Result<ExitCode> {
    let mode = resolve_mode(args.dry_run, args.yes, args.json, all_terminals())
        .unwrap_or_else(|message| usage_error(message));
    let Dirs {
        home,
        apps: app_dirs,
    } = dirs::resolve(DirInputs {
        is_macos: cfg!(target_os = "macos"),
        home: args.home.as_deref(),
        apps: &args.apps,
        env_home: std::env::var_os("HOME").map(PathBuf::from),
        config_app_dirs: &config.mac_clean.app_dirs,
    })
    .unwrap_or_else(|message| usage_error(message));
    // With --json, stdout carries only the report and stderr only fatal
    // errors.
    let human = !args.json;
    let show_progress = human && io::stderr().is_terminal();

    let kinds = effective_kinds(&args.kinds, config.mac_clean.enabled_kinds()?);
    let home =
        fs::canonicalize(&home).with_context(|| format!("cannot scan {}", home.display()))?;
    if !home.join("Library").is_dir() {
        anyhow::bail!(
            "cannot scan {}: it has no Library directory, so it is not a macOS home directory",
            home.display()
        );
    }
    // Directories named with --apps must exist: a mistyped one would make
    // installed apps look uninstalled.
    for dir in &args.apps {
        fs::read_dir(dir)
            .with_context(|| format!("cannot read app directory {}", dir.display()))?;
    }

    let progress = spinner(show_progress, "Looking for installed apps…".to_string());
    let apps = discover_apps(&app_dirs);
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

    // Paths are shown relative to the scanned home directory, as `~/...`.
    let ctx = RenderContext {
        now,
        cwd: None,
        home: Some(&home),
    };
    let wanted_leftovers = kinds.contains(&Kind::Leftover);
    let notes = notes(&found, wanted_leftovers, &app_dirs, args.older_than, &ctx);

    let items = &found.items;
    let table = render::table(items, &ctx);
    if human {
        if items.is_empty() {
            println!("Nothing to clean.");
            print_notes(&notes);
            return Ok(ExitCode::SUCCESS);
        }
        println!("{}", table.header);
        for row in &table.rows {
            println!("{row}");
        }
        println!();
        let total: u64 = items.iter().map(|item| item.size_bytes).sum();
        println!("{}", render::found_line(items.len(), total));
        print_notes(&notes);
    }

    let selected: Vec<usize> = match mode {
        Mode::DryRun => Vec::new(),
        Mode::DeleteAll => (0..items.len()).collect(),
        Mode::Interactive => {
            io::stdout().flush()?;
            let sizes: Vec<u64> = items.iter().map(|item| item.size_bytes).collect();
            let mut prompter = TerminalPrompter { wording: WORDING };
            match prompt::select(&mut prompter, &sizes, &table.rows)? {
                Selection::Delete(indices) => indices,
                Selection::Cancelled => {
                    println!("Nothing deleted.");
                    return Ok(ExitCode::SUCCESS);
                }
                Selection::Interrupted => return Ok(ExitCode::from(130)),
            }
        }
    };

    let mut outcomes = vec![Outcome::WouldDelete; items.len()];
    let progress = spinner(show_progress, String::new());
    for (done, &index) in selected.iter().enumerate() {
        let item = &items[index];
        progress.set_message(format!(
            "Deleting {}/{}: {}",
            done + 1,
            selected.len(),
            ctx.path(&item.path)
        ));
        outcomes[index] = match hx_mac_clean::delete(&home, &item.path) {
            Ok(()) => Outcome::Deleted,
            Err(err) => {
                if human {
                    progress.suspend(|| {
                        eprintln!("error: cannot delete {}: {err}", ctx.path(&item.path));
                    });
                }
                Outcome::Failed(err.to_string())
            }
        };
    }
    progress.finish_and_clear();

    let report = Report::new(&ReportInput {
        dry_run: mode == Mode::DryRun,
        home: &home,
        app_dirs: &app_dirs,
        apps_found: apps.bundles(),
        kinds: &kinds,
        leftovers_searched: found.leftovers_searched,
        items,
        outcomes: &outcomes,
        warnings: &found.warnings,
        fresh_leftovers: found.fresh_leftovers,
        now,
    });
    let summary = &report.summary;
    if !human {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else if mode == Mode::DryRun {
        println!("Dry run: nothing deleted.");
    } else {
        println!(
            "{}",
            render::deleted_line(summary.deleted, summary.deleted_bytes, summary.failed)
        );
    }
    Ok(if summary.failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

/// The kinds to search: those named with `--kind`, else those the config
/// file leaves enabled. In the order of `Kind::ALL`, each once.
fn effective_kinds(named: &[Kind], enabled: Vec<Kind>) -> Vec<Kind> {
    let mut kinds = if named.is_empty() {
        enabled
    } else {
        named.to_vec()
    };
    kinds.sort();
    kinds.dedup();
    kinds
}

/// The notes and warnings that follow the listing, one per line.
fn notes(
    found: &Scan,
    wanted_leftovers: bool,
    app_dirs: &[PathBuf],
    min_age: Duration,
    ctx: &RenderContext,
) -> Vec<String> {
    let mut lines = Vec::new();
    if wanted_leftovers && !found.leftovers_searched {
        let dirs: Vec<String> = app_dirs.iter().map(|dir| ctx.path(dir)).collect();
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
            render::items(found.warnings.len())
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
    use hx_mac_clean::ScanWarning;
    use std::path::Path;

    #[test]
    fn named_kinds_replace_the_enabled_ones() {
        let enabled = vec![Kind::Leftover, Kind::Cache];
        assert_eq!(effective_kinds(&[], enabled.clone()), enabled);
        assert_eq!(
            effective_kinds(&[Kind::Installer, Kind::Log, Kind::Installer], enabled),
            [Kind::Log, Kind::Installer]
        );
        assert!(effective_kinds(&[], Vec::new()).is_empty());
    }

    fn context(home: &Path) -> RenderContext<'_> {
        RenderContext {
            now: SystemTime::now(),
            cwd: None,
            home: Some(home),
        }
    }

    #[test]
    fn a_clean_scan_has_no_notes() {
        let found = Scan {
            leftovers_searched: true,
            ..Default::default()
        };
        let ctx = context(Path::new("/Users/u"));
        let day = Duration::from_secs(86_400);
        assert!(notes(&found, true, &[], 30 * day, &ctx).is_empty());
        // Leftovers were not asked for, so not searching them is no news.
        let found = Scan::default();
        assert!(notes(&found, false, &[], 30 * day, &ctx).is_empty());
    }

    #[test]
    fn notes_text() {
        let found = Scan {
            items: Vec::new(),
            warnings: vec![ScanWarning {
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
        let ctx = context(Path::new("/Users/u"));
        let lines = notes(
            &found,
            true,
            &app_dirs,
            Duration::from_secs(14 * 86_400),
            &ctx,
        );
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
