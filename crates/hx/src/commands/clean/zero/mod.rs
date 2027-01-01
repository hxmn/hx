//! `hx clean --zero-bytes`: lists files with only zero bytes and deletes the
//! confirmed ones.

mod render;
mod report;

use std::ops::ControlFlow;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::SystemTime;

use hx_clean::{
    GitCheck, ScannedFile, Skipped, Warning, check_git, delete_zero_file, find_zero_files,
    is_older_than, scan_files,
};

use super::{chosen_roots, current_dir, delete_selected, home_dir, print_skipped, scan_options};
use crate::cli::CleanArgs;
use crate::ui::listing::choose_rows;
use crate::ui::mode::RunMode;
use crate::ui::output::{Output, exit_code, print_json};
use crate::ui::prompt::Wording;
use crate::ui::text::{RenderContext, plural};
use report::{Report, ReportInput};

const WORDING: Wording = Wording {
    verb: "Delete",
    one: "file",
    many: "files",
    pick: "Select files to delete",
};

struct Found {
    roots: Vec<PathBuf>,
    files: Vec<ScannedFile>,
    skipped: Vec<Skipped>,
    git_missing: bool,
    warnings: Vec<Warning>,
    now: SystemTime,
}

pub fn run(args: &CleanArgs, mode: &RunMode, output: Output) -> anyhow::Result<ExitCode> {
    let found = find_files(args, output)?;
    let files = &found.files;
    let (current_dir, home) = (current_dir(), home_dir());
    let cx = RenderContext {
        now: found.now,
        current_dir: current_dir.as_deref(),
        home: home.as_deref(),
    };

    let table = render::table(files, &cx);
    if output.human {
        if files.is_empty() {
            println!("No files with only zero bytes found.");
            print_notes(&found, &cx);
            return Ok(ExitCode::SUCCESS);
        }
        table.print(&render::found_line(files));
        print_notes(&found, &cx);
    }

    let sizes: Vec<u64> = files.iter().map(|file| file.size_bytes).collect();
    let selected = match choose_rows(mode, WORDING, &sizes, &table.rows, "Nothing deleted.")? {
        ControlFlow::Continue(selected) => selected,
        ControlFlow::Break(code) => return Ok(code),
    };
    let outcomes = delete_selected(
        files,
        &selected,
        output,
        &cx,
        |file| &file.path,
        delete_zero_file,
    );

    let report = Report::new(&ReportInput {
        dry_run: *mode == RunMode::DryRun,
        roots: &found.roots,
        git_missing: found.git_missing,
        files,
        outcomes: &outcomes,
        skipped: &found.skipped,
        warnings: &found.warnings,
        now: found.now,
    });
    if !output.human {
        print_json(&report)?;
    } else if *mode == RunMode::DryRun {
        println!("Dry run: nothing deleted.");
    } else {
        println!("{}", render::deleted_line(&report.summary));
    }
    Ok(exit_code(report.summary.failed))
}

fn find_files(args: &CleanArgs, output: Output) -> anyhow::Result<Found> {
    let roots = chosen_roots(args)?;
    let progress = output.start_spinner("Scanning for files…".to_string());
    let scanned = scan_files(&roots, &scan_options(args));
    progress.finish_and_clear();
    let mut scanned = scanned?;

    let now = SystemTime::now();
    if let Some(min_age) = args.older_than {
        let is_old = |file: &ScannedFile| is_older_than(file.last_modified, now, min_age);
        scanned.files.retain(is_old);
    }
    let total = scanned.files.len();
    let progress = output.start_spinner(format!("Reading {}…", plural(total, "file", "files")));
    let zero = find_zero_files(scanned.files, &|done| {
        progress.set_message(format!("Reading {done}/{total} files…"));
    });
    progress.set_message("Asking git about the files…");
    let GitCheck {
        kept: mut files,
        skipped,
        git_missing,
    } = check_git(zero.files, |file| &file.path);
    progress.finish_and_clear();

    sort(&mut files);
    let mut warnings = scanned.warnings;
    warnings.extend(zero.warnings);
    warnings.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Found {
        roots: scanned.roots,
        files,
        skipped,
        git_missing,
        warnings,
        now,
    })
}

fn sort(files: &mut [ScannedFile]) {
    files.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.path.cmp(&b.path))
    });
}

fn print_notes(found: &Found, cx: &RenderContext) {
    print_skipped(&found.skipped, "tracked by git", cx);
    if found.git_missing {
        eprintln!("warning: git not found; the files may include some that git tracks");
    }
    if !found.warnings.is_empty() {
        eprintln!(
            "warning: {} could not be read",
            plural(found.warnings.len(), "path", "paths")
        );
    }
}
