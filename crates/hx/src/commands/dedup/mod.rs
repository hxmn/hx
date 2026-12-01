//! `hx dedup`: the pipeline of plan US-03, section 3.2.

mod ask;
mod render;
mod report;

use std::env;
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::SystemTime;

use anyhow::Context;
use hx_dedup::{
    CACHE_FILE_NAME, FindOptions, Found, HashCache, Mode, Progress, apply, find, overlapping,
    remove_emptied_dirs,
};

use crate::cli::{DedupArgs, usage_error};
use crate::ui::mode::{self, all_terminals, resolve_mode};
use crate::ui::progress::spinner;
use crate::ui::prompt::{self, Selection, TerminalPrompter};
use crate::ui::text::{RenderContext, plural};
use ask::{AskDir, Dirs, TerminalAsker};
use report::{Outcome, Summary};

pub fn run(args: &DedupArgs) -> anyhow::Result<ExitCode> {
    let terminals = all_terminals();
    let run_mode = resolve_mode(args.dry_run, args.yes, false, terminals)
        .unwrap_or_else(|message| usage_error(message));
    let action = args.mode;
    let home = env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from);
    let show_progress = io::stderr().is_terminal();

    let mut asker = TerminalAsker { home: home.clone() };
    let asker = terminals.then_some(&mut asker as &mut dyn AskDir);
    let (duplicates, originals) =
        match ask::complete(args.duplicates.clone(), args.originals.clone(), asker)? {
            Dirs::Complete {
                duplicates,
                originals,
            } => (duplicates, originals),
            Dirs::Missing => usage_error(
                "pass --duplicates <DIR> and --originals <DIR>, or run in a terminal to be asked",
            ),
            Dirs::Cancelled => {
                println!("Nothing changed.");
                return Ok(ExitCode::SUCCESS);
            }
            Dirs::Interrupted => return Ok(ExitCode::from(130)),
        };
    let duplicates = directory(&duplicates)?;
    let originals = originals
        .iter()
        .map(|dir| directory(dir))
        .collect::<anyhow::Result<Vec<_>>>()?;
    if let Some(original) = overlapping(&duplicates, &originals) {
        usage_error(&format!(
            "--duplicates {} and --originals {} overlap: neither may be inside the other",
            duplicates.display(),
            original.display()
        ));
    }
    if action == Mode::Hardlink {
        check_same_device(&duplicates, &originals)?;
    }

    let mut notes = Vec::new();
    let cache_path = hx_core::dirs::cache_dir(
        env::var_os("XDG_CACHE_HOME").as_deref(),
        home.as_deref().map(Path::as_os_str),
    )
    .map(|dir| dir.join(CACHE_FILE_NAME));
    let mut cache = match cache_path {
        Some(path) => {
            let (cache, problem) = HashCache::load(path);
            if let Some(problem) = problem {
                notes.push(format!("warning: ignored the hash cache: {problem}"));
            }
            cache
        }
        None => HashCache::disabled(),
    };

    let progress = spinner(show_progress, "Scanning…".to_string());
    let options = FindOptions {
        duplicates: &duplicates,
        originals: &originals,
        hidden: args.hidden,
        min_size: args.min_size,
    };
    let found = find(&options, &mut cache, &|step| match step {
        Progress::Hashing { done, total } => {
            progress.set_message(format!("Hashing {done}/{total} files…"));
        }
    });
    progress.finish_and_clear();
    let saved = cache.save();
    if let Some(err) = found.cache_error.clone().or(saved.err()) {
        notes.push(format!("warning: could not save the hash cache: {err}"));
    }
    notes.splice(0..0, found_notes(&found));

    let cwd = env::current_dir().ok();
    let ctx = RenderContext {
        now: SystemTime::now(),
        cwd: cwd.as_deref(),
        home: home.as_deref(),
    };
    let matches = &found.matches;
    let table = render::table(matches, &ctx);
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

    let selected: Vec<usize> = match run_mode {
        mode::Mode::DryRun => Vec::new(),
        mode::Mode::DeleteAll => (0..matches.len()).collect(),
        mode::Mode::Interactive => {
            io::stdout().flush()?;
            let sizes: Vec<u64> = matches.iter().map(|m| m.size_bytes).collect();
            let mut prompter = TerminalPrompter {
                wording: render::wording(action),
            };
            match prompt::select(&mut prompter, &sizes, &table.rows)? {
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
    let progress = spinner(show_progress, String::new());
    for (n, &index) in selected.iter().enumerate() {
        let m = &matches[index];
        let shown = ctx.path(&m.duplicate);
        progress.set_message(format!("{doing} {}/{}: {shown}", n + 1, selected.len()));
        outcomes[index] = match apply(action, &duplicates, m) {
            Ok(()) => {
                if action == Mode::Delete {
                    deleted.push(m.duplicate.clone());
                }
                Outcome::Done
            }
            Err(err) => {
                progress.suspend(|| eprintln!("error: cannot {verb} {shown}: {err}"));
                Outcome::Failed(err.to_string())
            }
        };
    }
    progress.finish_and_clear();
    let removed_dirs = remove_emptied_dirs(&duplicates, &deleted);

    let summary = Summary::new(matches, &outcomes);
    if run_mode == mode::Mode::DryRun {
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

/// The canonical form of a directory given on the command line.
fn directory(dir: &Path) -> anyhow::Result<PathBuf> {
    let canonical =
        fs::canonicalize(dir).with_context(|| format!("cannot scan {}", dir.display()))?;
    if !canonical.is_dir() {
        anyhow::bail!("cannot scan {}: not a directory", dir.display());
    }
    Ok(canonical)
}

/// Hard links cannot cross file systems: refuse before doing anything.
fn check_same_device(duplicates: &Path, originals: &[PathBuf]) -> anyhow::Result<()> {
    let device = |dir: &Path| -> anyhow::Result<u64> {
        let meta = fs::metadata(dir).with_context(|| format!("cannot scan {}", dir.display()))?;
        Ok(hx_dedup::model::dev_ino(&meta).0)
    };
    let expected = device(duplicates)?;
    for original in originals {
        if device(original)? != expected {
            usage_error(&format!(
                "--mode hardlink needs --duplicates and --originals on the same file system, \
                 and {} is on another one",
                original.display()
            ));
        }
    }
    Ok(())
}

/// The notes about the scan that follow the listing, one per line.
fn found_notes(found: &Found) -> Vec<String> {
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
        assert!(found_notes(&Found::default()).is_empty());
    }

    #[test]
    fn notes_text() {
        let found = Found {
            already_linked: 2,
            warnings: vec![Warning {
                path: PathBuf::from("/o/locked"),
                message: "Permission denied (os error 13)".into(),
            }],
            ..Default::default()
        };
        assert_eq!(
            found_notes(&found),
            [
                "note: left out 2 files already hard-linked to an original",
                "warning: left out 1 path that could not be read",
            ]
        );
    }

    #[test]
    fn directories_must_exist_and_be_directories() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("file");
        fs::write(&file, "x").unwrap();
        let err = directory(&file).unwrap_err().to_string();
        assert!(err.ends_with("not a directory"), "{err}");
        assert!(directory(&tmp.path().join("missing")).is_err());
        assert_eq!(
            directory(tmp.path()).unwrap(),
            fs::canonicalize(tmp.path()).unwrap()
        );
    }
}
