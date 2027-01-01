//! `hx dedup`: lists duplicates and deletes or links the confirmed ones.

mod ask;
mod dirs;
mod render;
mod report;

use std::env;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::SystemTime;

use hx_core::files::remove_emptied_dirs;
use hx_dedup::{
    CACHE_FILE_NAME, FindOptions, Found, HashCache, Match, Mode, Progress, apply, find_matches,
};

use crate::cli::{DedupArgs, usage_error};
use crate::ui::listing::choose_rows;
use crate::ui::mode::{RunMode, is_interactive, resolve_run_mode};
use crate::ui::output::{Output, exit_code, print_json};
use crate::ui::text::{RenderContext, error_chain, plural};
use ask::{AskDir, DedupDirs, TerminalAsker};
use report::{Outcome, Report, ReportInput, Summary};

const NOTHING_CHANGED: &str = "Nothing changed.";

pub fn run(args: &DedupArgs) -> anyhow::Result<ExitCode> {
    let terminals = is_interactive();
    let run_mode = resolve_run_mode(args.dry_run, args.yes, args.json, terminals)
        .unwrap_or_else(|message| usage_error(message));
    let action = args.mode;
    let home = env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from);
    let output = Output::new(args.json);

    let can_ask = terminals && output.human;
    let (duplicates, originals) = match complete_dirs(args, home.clone(), can_ask)? {
        ControlFlow::Continue(dirs) => dirs,
        ControlFlow::Break(code) => return Ok(code),
    };
    let (duplicates, originals) = dirs::check_dirs(&duplicates, &originals, action)?;

    let cache_path = hx_core::dirs::cache_dir(
        env::var_os("XDG_CACHE_HOME").as_deref(),
        home.as_deref().map(Path::as_os_str),
    )
    .map(|dir| dir.join(CACHE_FILE_NAME));
    let options = FindOptions {
        duplicates: &duplicates,
        originals: &originals,
        hidden: args.hidden,
        min_size: args.min_size,
    };
    let (found, notes) = find_duplicates(&options, cache_path.as_deref(), output);

    let current_dir = env::current_dir().ok();
    let cx = RenderContext {
        now: SystemTime::now(),
        current_dir: current_dir.as_deref(),
        home: home.as_deref(),
    };
    let matches = &found.matches;
    let table = render::table(matches, &cx);
    if output.human {
        if matches.is_empty() {
            println!("No duplicates found.");
            print_notes(&notes);
            return Ok(ExitCode::SUCCESS);
        }
        let total: u64 = matches.iter().map(|m| m.size_bytes).sum();
        table.print(&render::found_line(matches.len(), total));
        print_notes(&notes);
    }

    let sizes: Vec<u64> = matches.iter().map(|m| m.size_bytes).collect();
    let wording = render::wording(action);
    let selected = match choose_rows(&run_mode, wording, &sizes, &table.rows, NOTHING_CHANGED)? {
        ControlFlow::Continue(selected) => selected,
        ControlFlow::Break(code) => return Ok(code),
    };
    let outcomes = apply_selected(action, &duplicates, matches, &selected, output, &cx);
    let removed_dirs = remove_emptied_dirs(&duplicates, &deleted_files(action, matches, &outcomes));

    let summary = Summary::new(matches, &outcomes);
    if !output.human {
        print_json(&Report::new(&ReportInput {
            dry_run: run_mode == RunMode::DryRun,
            mode: action,
            duplicates: &duplicates,
            originals: &originals,
            cache: cache_path.as_deref(),
            found: &found,
            outcomes: &outcomes,
            removed_dirs,
        }))?;
    } else if run_mode == RunMode::DryRun {
        println!("Dry run: nothing changed.");
    } else {
        println!(
            "{}",
            render::done_line(
                action,
                summary.done,
                summary.done_bytes,
                removed_dirs,
                summary.failed
            )
        );
    }
    Ok(exit_code(summary.failed))
}

fn complete_dirs(
    args: &DedupArgs,
    home: Option<PathBuf>,
    can_ask: bool,
) -> anyhow::Result<ControlFlow<ExitCode, (PathBuf, Vec<PathBuf>)>> {
    let mut asker = TerminalAsker { home };
    let asker = can_ask.then_some(&mut asker as &mut dyn AskDir);
    Ok(
        match ask::ask_missing_dirs(args.duplicates.clone(), args.originals.clone(), asker)? {
            DedupDirs::Complete {
                duplicates,
                originals,
            } => ControlFlow::Continue((duplicates, originals)),
            DedupDirs::Missing => usage_error(
                "pass --duplicates <DIR> and --originals <DIR>, or run in a terminal to be asked",
            ),
            DedupDirs::Cancelled => {
                println!("{NOTHING_CHANGED}");
                ControlFlow::Break(ExitCode::SUCCESS)
            }
            DedupDirs::Interrupted => ControlFlow::Break(ExitCode::from(130)),
        },
    )
}

fn find_duplicates(
    options: &FindOptions,
    cache_path: Option<&Path>,
    output: Output,
) -> (Found, Vec<String>) {
    let (mut cache, load_error) = match cache_path {
        Some(path) => HashCache::load(path.to_path_buf()),
        None => (HashCache::new(), None),
    };
    let progress = output.start_spinner("Scanning…".to_string());
    let found = find_matches(options, &mut cache, &|step| match step {
        Progress::Hashing { done, total } => {
            progress.set_message(format!("Hashing {done}/{total} files…"));
        }
    });
    progress.finish_and_clear();
    let save_error = cache.save().err();

    let mut notes = scan_notes(&found);
    if let Some(err) = &load_error {
        notes.push(format!(
            "warning: ignored the hash cache: {}",
            error_chain(err)
        ));
    }
    if let Some(err) = found.cache_error.as_ref().or(save_error.as_ref()) {
        notes.push(format!(
            "warning: could not save the hash cache: {}",
            error_chain(err)
        ));
    }
    (found, notes)
}

fn apply_selected(
    action: Mode,
    duplicates: &Path,
    matches: &[Match],
    selected: &[usize],
    output: Output,
    cx: &RenderContext,
) -> Vec<Outcome> {
    let (doing, verb) = match action {
        Mode::Delete => ("Deleting", "delete"),
        Mode::Symlink | Mode::Hardlink => ("Linking", "replace"),
    };
    let mut outcomes = vec![Outcome::Planned; matches.len()];
    let progress = output.start_spinner(String::new());
    for (n, &index) in selected.iter().enumerate() {
        let (Some(m), Some(outcome)) = (matches.get(index), outcomes.get_mut(index)) else {
            continue;
        };
        let shown = cx.path(&m.duplicate);
        progress.set_message(format!("{doing} {}/{}: {shown}", n + 1, selected.len()));
        *outcome = match apply(action, duplicates, m) {
            Ok(()) => Outcome::Done,
            Err(err) => {
                let reason = error_chain(&err);
                output.print_row_error(&progress, &format!("cannot {verb} {shown}: {reason}"));
                Outcome::Failed(reason)
            }
        };
    }
    progress.finish_and_clear();
    outcomes
}

fn deleted_files(action: Mode, matches: &[Match], outcomes: &[Outcome]) -> Vec<PathBuf> {
    if action != Mode::Delete {
        return Vec::new();
    }
    matches
        .iter()
        .zip(outcomes)
        .filter(|(_, outcome)| **outcome == Outcome::Done)
        .map(|(m, _)| m.duplicate.clone())
        .collect()
}

fn scan_notes(found: &Found) -> Vec<String> {
    let mut lines = Vec::new();
    if found.already_linked > 0 {
        lines.push(format!(
            "note: left out {} already hard-linked to an original",
            plural(found.already_linked, "file", "files")
        ));
    }
    if !found.warnings.is_empty() {
        lines.push(format!(
            "warning: left out {} that could not be read",
            plural(found.warnings.len(), "path", "paths")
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
    use hx_dedup::Warning;

    #[test]
    fn a_clean_scan_has_no_notes() {
        assert_eq!(scan_notes(&Found::default()), Vec::<String>::new());
    }

    #[test]
    fn notes_count_what_was_left_out() {
        let found = Found {
            already_linked: 2,
            warnings: vec![Warning {
                path: PathBuf::from("/o/locked"),
                message: "Permission denied (os error 13)".into(),
            }],
            ..Default::default()
        };
        assert_eq!(
            scan_notes(&found),
            [
                "note: left out 2 files already hard-linked to an original",
                "warning: left out 1 path that could not be read",
            ]
        );
    }
}
