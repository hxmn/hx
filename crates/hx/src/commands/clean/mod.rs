//! `hx clean`: the pipeline of plan section 4.2.

mod render;

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::SystemTime;

use hx_clean::{
    Artifact, GitCheck, RuleSet, ScanOptions, ScanWarning, SkipReason, Skipped, check_git,
    discover, measure, retain_older_than,
};

use crate::cli::{CleanArgs, usage_error};
use crate::config::Config;
use render::{RenderContext, plural};

/// What happens after the listing.
#[derive(Debug, PartialEq, Eq)]
enum Mode {
    DryRun,
    DeleteAll,
}

/// The mode table of plan 4.2. `Err` is a usage error message.
fn resolve_mode(dry_run: bool, yes: bool) -> Result<Mode, &'static str> {
    if dry_run {
        Ok(Mode::DryRun)
    } else if yes {
        Ok(Mode::DeleteAll)
    } else {
        Err("pass --dry-run to list or --yes to delete without asking")
    }
}

pub fn run(args: &CleanArgs, config: &Config) -> anyhow::Result<ExitCode> {
    let mode = resolve_mode(args.dry_run, args.yes).unwrap_or_else(|message| usage_error(message));

    let rules = RuleSet::from_config(&config.clean)?;
    let roots = if args.paths.is_empty() {
        vec![std::env::current_dir()?]
    } else {
        args.paths.clone()
    };
    let opts = ScanOptions {
        hidden: args.hidden,
        exclude: default_excludes(),
    };
    let discovery = discover(&roots, &rules, &opts)?;

    let now = SystemTime::now();
    let mut artifacts = discovery.artifacts;
    if let Some(min_age) = args.older_than {
        retain_older_than(&mut artifacts, now, min_age);
    }
    let GitCheck {
        kept: mut artifacts,
        skipped,
        git_missing,
    } = check_git(artifacts);
    measure(&mut artifacts);
    sort(&mut artifacts);

    let cwd = std::env::current_dir().ok().and_then(canonical);
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .and_then(canonical);
    let ctx = RenderContext {
        now,
        cwd: cwd.as_deref(),
        home: home.as_deref(),
    };

    if artifacts.is_empty() {
        println!("Nothing to clean.");
        print_notes(&skipped, git_missing, &discovery.warnings, &ctx);
        return Ok(ExitCode::SUCCESS);
    }
    let table = render::table(&artifacts, &ctx);
    println!("{}", table.header);
    for row in &table.rows {
        println!("{row}");
    }
    println!();
    println!("{}", render::found_line(&artifacts));
    print_notes(&skipped, git_missing, &discovery.warnings, &ctx);

    let selected: Vec<usize> = match mode {
        Mode::DryRun => {
            println!("Dry run: nothing deleted.");
            return Ok(ExitCode::SUCCESS);
        }
        Mode::DeleteAll => (0..artifacts.len()).collect(),
    };

    let mut deleted = 0;
    let mut deleted_bytes = 0;
    let mut failed = 0;
    for &index in &selected {
        let artifact = &artifacts[index];
        match hx_clean::delete(artifact) {
            Ok(()) => {
                deleted += 1;
                deleted_bytes += artifact.size_bytes;
            }
            Err(err) => {
                failed += 1;
                eprintln!("error: cannot delete {}: {err}", ctx.path(&artifact.path));
            }
        }
    }
    println!("{}", render::deleted_line(deleted, deleted_bytes, failed));
    Ok(if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

/// Largest first; ties by path.
fn sort(artifacts: &mut [Artifact]) {
    artifacts.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.path.cmp(&b.path))
    });
}

fn canonical(path: PathBuf) -> Option<PathBuf> {
    fs::canonicalize(path).ok()
}

/// Paths never entered: `~/Library` on macOS, which holds application data
/// rather than projects.
fn default_excludes() -> Vec<PathBuf> {
    if !cfg!(target_os = "macos") {
        return Vec::new();
    }
    std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join("Library"))
        .and_then(canonical)
        .into_iter()
        .collect()
}

fn print_notes(
    skipped: &[Skipped],
    git_missing: bool,
    warnings: &[ScanWarning],
    ctx: &RenderContext,
) {
    for skip in skipped {
        let path = ctx.path(&skip.artifact.path);
        match &skip.reason {
            SkipReason::GitTracked => {
                eprintln!("note: skipped {path}: contains files tracked by git");
            }
            SkipReason::GitCheckFailed(detail) => {
                eprintln!("note: skipped {path}: git check failed: {detail}");
            }
        }
    }
    if git_missing {
        eprintln!("warning: git not found; directories were not checked for tracked files");
    }
    if !warnings.is_empty() {
        eprintln!(
            "warning: {} could not be read",
            plural(warnings.len(), "directory", "directories")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dry_run_mode() {
        assert_eq!(resolve_mode(true, false), Ok(Mode::DryRun));
    }

    #[test]
    fn yes_mode() {
        assert_eq!(resolve_mode(false, true), Ok(Mode::DeleteAll));
    }

    #[test]
    fn no_mode_flag_is_usage_error() {
        assert!(resolve_mode(false, false).is_err());
    }

    #[test]
    fn sort_is_largest_first_then_path() {
        let artifact = |path: &str, size| Artifact {
            path: PathBuf::from(path),
            dir_name: "target".into(),
            rule: "rust".into(),
            project: PathBuf::from("/"),
            last_modified: None,
            size_bytes: size,
        };
        let mut artifacts = vec![artifact("/b", 1), artifact("/c", 5), artifact("/a", 1)];
        sort(&mut artifacts);
        let paths: Vec<_> = artifacts.iter().map(|a| a.path.to_str().unwrap()).collect();
        assert_eq!(paths, ["/c", "/a", "/b"]);
    }
}
