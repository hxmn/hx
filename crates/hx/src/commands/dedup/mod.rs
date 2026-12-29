//! `hx dedup`: lists duplicates and deletes or links the confirmed ones.

mod ask;
mod dirs;
mod render;
mod report;

use std::env;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::SystemTime;

use anyhow::Context;
use hx_dedup::{
    CACHE_FILE_NAME, FindOptions, Found, HashCache, Mode, Progress, apply, find_matches,
    remove_emptied_dirs,
};

use crate::cli::{DedupArgs, usage_error};
use crate::ui::mode::{self, is_interactive, resolve_run_mode};
use crate::ui::progress::start_spinner;
use crate::ui::prompt::{self, Selection, TerminalPrompter};
use crate::ui::text::{RenderContext, error_chain, plural};
use ask::{AskDir, DedupDirs, TerminalAsker};
use report::{Outcome, Report, ReportInput, Summary};

pub fn run(args: &DedupArgs) -> anyhow::Result<ExitCode> {
    let terminals = is_interactive();
    let run_mode = resolve_run_mode(args.dry_run, args.yes, args.json, terminals)
        .unwrap_or_else(|message| usage_error(message));
    let action = args.mode;
    let home = env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from);
    let human = !args.json;
    let show_progress = human && io::stderr().is_terminal();

    let mut asker = TerminalAsker { home: home.clone() };
    let asker = (terminals && human).then_some(&mut asker as &mut dyn AskDir);
    let (duplicates, originals) =
        match ask::ask_missing_dirs(args.duplicates.clone(), args.originals.clone(), asker)? {
            DedupDirs::Complete {
                duplicates,
                originals,
            } => (duplicates, originals),
            DedupDirs::Missing => usage_error(
                "pass --duplicates <DIR> and --originals <DIR>, or run in a terminal to be asked",
            ),
            DedupDirs::Cancelled => {
                println!("Nothing changed.");
                return Ok(ExitCode::SUCCESS);
            }
            DedupDirs::Interrupted => return Ok(ExitCode::from(130)),
        };
    let (duplicates, originals) = dirs::check_dirs(&duplicates, &originals, action)?;

    let mut notes = Vec::new();
    let cache_path = hx_core::dirs::cache_dir(
        env::var_os("XDG_CACHE_HOME").as_deref(),
        home.as_deref().map(Path::as_os_str),
    )
    .map(|dir| dir.join(CACHE_FILE_NAME));
    let mut cache = match &cache_path {
        Some(path) => {
            let (cache, problem) = HashCache::load(path.clone());
            if let Some(problem) = problem {
                notes.push(format!(
                    "warning: ignored the hash cache: {}",
                    error_chain(&problem)
                ));
            }
            cache
        }
        None => HashCache::new(),
    };

    let progress = start_spinner(show_progress, "Scanning…".to_string());
    let options = FindOptions {
        duplicates: &duplicates,
        originals: &originals,
        hidden: args.hidden,
        min_size: args.min_size,
    };
    let found = find_matches(&options, &mut cache, &|step| match step {
        Progress::Hashing { done, total } => {
            progress.set_message(format!("Hashing {done}/{total} files…"));
        }
    });
    progress.finish_and_clear();
    let saved = cache.save();
    if let Some(err) = found.cache_error.as_ref().or(saved.as_ref().err()) {
        notes.push(format!(
            "warning: could not save the hash cache: {}",
            error_chain(err)
        ));
    }
    notes.splice(0..0, scan_notes(&found));

    let current_dir = env::current_dir().ok();
    let cx = RenderContext {
        now: SystemTime::now(),
        current_dir: current_dir.as_deref(),
        home: home.as_deref(),
    };
    let matches = &found.matches;
    let table = render::table(matches, &cx);
    if human {
        if matches.is_empty() {
            println!("No duplicates found.");
            print_notes(&notes);
            return Ok(ExitCode::SUCCESS);
        }
        println!("{}", table.header);
        for row in &table.rows {
            println!("{row}");
        }
        println!();
        let total: u64 = matches.iter().map(|m| m.size_bytes).sum();
        println!("{}", render::found_line(matches.len(), total));
        print_notes(&notes);
    }

    let selected: Vec<usize> = match run_mode {
        mode::RunMode::DryRun => Vec::new(),
        mode::RunMode::DeleteAll => (0..matches.len()).collect(),
        mode::RunMode::Interactive => {
            io::stdout().flush().context("cannot write to stdout")?;
            let sizes: Vec<u64> = matches.iter().map(|m| m.size_bytes).collect();
            let mut prompter = TerminalPrompter {
                wording: render::wording(action),
            };
            match prompt::select_rows(&mut prompter, &sizes, &table.rows)? {
                Selection::Delete(indices) => indices,
                Selection::Cancelled => {
                    println!("Nothing changed.");
                    return Ok(ExitCode::SUCCESS);
                }
                Selection::Interrupted => return Ok(ExitCode::from(130)),
            }
        }
    };

    let mut outcomes = vec![Outcome::Planned; matches.len()];
    let mut deleted = Vec::new();
    let (doing, verb) = match action {
        Mode::Delete => ("Deleting", "delete"),
        Mode::Symlink | Mode::Hardlink => ("Linking", "replace"),
    };
    let progress = start_spinner(show_progress, String::new());
    for (n, &index) in selected.iter().enumerate() {
        let m = &matches[index];
        let shown = cx.path(&m.duplicate);
        progress.set_message(format!("{doing} {}/{}: {shown}", n + 1, selected.len()));
        outcomes[index] = match apply(action, &duplicates, m) {
            Ok(()) => {
                if action == Mode::Delete {
                    deleted.push(m.duplicate.clone());
                }
                Outcome::Done
            }
            Err(err) => {
                let reason = error_chain(&err);
                if human {
                    progress.suspend(|| eprintln!("error: cannot {verb} {shown}: {reason}"));
                }
                Outcome::Failed(reason)
            }
        };
    }
    progress.finish_and_clear();
    let removed_dirs = remove_emptied_dirs(&duplicates, &deleted);

    let summary = Summary::new(matches, &outcomes);
    if !human {
        let report = Report::new(&ReportInput {
            dry_run: run_mode == mode::RunMode::DryRun,
            mode: action,
            duplicates: &duplicates,
            originals: &originals,
            cache: cache_path.as_deref(),
            found: &found,
            outcomes: &outcomes,
            removed_dirs,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&report).context("cannot write the report")?
        );
    } else if run_mode == mode::RunMode::DryRun {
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
    Ok(if summary.failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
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
        assert!(scan_notes(&Found::default()).is_empty());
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
