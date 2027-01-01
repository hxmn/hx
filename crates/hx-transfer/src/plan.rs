//! Where every file goes (ADR-0018).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use rayon::prelude::*;

use crate::assign::{Pending, Planner, formatted_target, join};
use crate::date::find_date;
use crate::format::Format;
use crate::model::{Action, FileDate, Item, Kind, Warning};
use crate::name::Target;
use crate::scan::{Entry, Scan, ScanOptions, scan_dir};
use crate::source::{PlanError, Source, absolute_path, exists, read_source, real_path};

/// What the user asked for.
#[derive(Debug, Clone, Copy)]
pub struct PlanOptions<'a> {
    /// Copy or move.
    pub action: Action,
    /// The sources as they were typed.
    pub sources: &'a [PathBuf],
    /// The destination as it was typed.
    pub destination: &'a Path,
    /// The directories to build.
    pub dir_format: Option<&'a Format>,
    /// The names to give.
    pub name_format: Option<&'a Format>,
    /// With a format, also take hidden files. Without one they always are.
    pub hidden: bool,
}

impl PlanOptions<'_> {
    pub(crate) fn formats(&self) -> impl Iterator<Item = &Format> {
        self.dir_format.into_iter().chain(self.name_format)
    }

    pub(crate) fn has_format(&self) -> bool {
        self.formats().next().is_some()
    }
}

/// How far planning is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// Looking for the date of each file.
    Dating {
        /// Files that are done.
        done: usize,
        /// All files.
        total: usize,
    },
    /// Looking for a free path for each file.
    Placing {
        /// Files that are done.
        done: usize,
        /// All files.
        total: usize,
    },
}

/// A directory that is created for a source directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedDir {
    /// The source directory.
    pub source: PathBuf,
    /// The directory that gets its content.
    pub target: PathBuf,
}

/// Everything a run is going to do.
#[derive(Debug, Default)]
pub struct Plan {
    /// Every file, symlink and whole directory.
    pub items: Vec<Item>,
    /// Directories to create, parents first.
    pub dirs: Vec<PlannedDir>,
    /// Source directories that stay when their files are moved.
    pub roots: Vec<PathBuf>,
    /// How many hidden files and directories were left out.
    pub hidden: usize,
    /// How many symlinks were left out.
    pub symlinks: usize,
    /// What could not be read.
    pub warnings: Vec<Warning>,
}

/// Finds every file and gives it a target. Changes nothing.
///
/// # Errors
///
/// Fails when a source cannot be read and when the sources do not fit to the
/// destination. Anything unreadable below a source is a warning.
pub fn plan_transfer(
    options: &PlanOptions,
    on_progress: &(dyn Fn(Progress) + Sync),
) -> Result<Plan, PlanError> {
    let destination = absolute_path(options.destination)?;
    let is_dir = destination.is_dir();
    let must_be_dir = options.has_format() && exists(&destination)
        || !options.has_format() && options.sources.len() > 1;
    if must_be_dir && !is_dir {
        return Err(PlanError::NotDirectory(destination));
    }
    let sources = options
        .sources
        .iter()
        .map(|path| read_source(path, options, &destination, is_dir))
        .collect::<Result<Vec<_>, _>>()?;

    let mut plan = Plan::default();
    let mut pending = Vec::new();
    for source in &sources {
        if source.metadata.is_dir() {
            plan.add_dir(source, &sources, options, &destination, &mut pending)?;
        } else {
            plan.add_file(source, options, &mut pending);
        }
    }
    let dates = find_dates(&pending, options, on_progress);
    let mut planner = Planner::default();
    let total = pending.len();
    for (done, (pending, date)) in pending.into_iter().zip(dates).enumerate() {
        on_progress(Progress::Placing { done, total });
        let target = formatted_target(&pending, date, options, &destination);
        planner.place(pending.entry, target, date);
    }
    plan.items.append(&mut planner.items);
    Ok(plan)
}

/// The plan that moves `source` to `target` file by file.
#[must_use]
pub(crate) fn plan_tree(source: &Path, target: &Path) -> Plan {
    let mut plan = Plan::default();
    let scan = scan_dir(source, &ScanOptions::default());
    let mut planner = Planner::default();
    plan.add_dirs(source, target, &scan);
    for pending in plan.add_scan(target, scan) {
        planner.place(pending.entry, pending.target, None);
    }
    plan.items = planner.items;
    plan
}

impl Plan {
    fn add_file(&mut self, source: &Source, options: &PlanOptions, pending: &mut Vec<Pending>) {
        if source.metadata.is_symlink() && options.has_format() {
            self.symlinks += 1;
            return;
        }
        let path = source.path.clone();
        match Entry::new(path.clone(), PathBuf::new(), &source.metadata) {
            Some(entry) => pending.push(Pending {
                entry,
                target: source.target.clone(),
            }),
            None => self.warnings.push(Warning {
                path,
                message: "not a file, directory or symlink".to_string(),
            }),
        }
    }

    fn add_dir(
        &mut self,
        source: &Source,
        sources: &[Source],
        options: &PlanOptions,
        destination: &Path,
        pending: &mut Vec<Pending>,
    ) -> Result<(), PlanError> {
        let real_source = fs::canonicalize(&source.path).map_err(|err| PlanError::Source {
            path: source.path.clone(),
            source: err,
        })?;
        if options.has_format() {
            let inside = fs::canonicalize(destination).ok().and_then(|dir| {
                let inside = dir.strip_prefix(&real_source).ok()?;
                (inside != Path::new("")).then(|| inside.to_path_buf())
            });
            let scan_options = ScanOptions {
                skip_hidden: !options.hidden,
                skip_symlinks: true,
                excluded: inside,
            };
            let scan = scan_dir(&source.path, &scan_options);
            pending.extend(self.add_scan(destination, scan));
            self.roots.push(source.path.clone());
            return Ok(());
        }
        let target = &source.target;
        if real_path(target).is_ok_and(|target| target.starts_with(&real_source)) {
            return Err(PlanError::IntoItself {
                source_dir: source.path.clone(),
                target: target.clone(),
            });
        }
        let is_shared = sources.iter().any(|other| other.is_content)
            || sources
                .iter()
                .filter(|other| other.target == *target)
                .count()
                > 1;
        if options.action == Action::Move && !exists(target) && !is_shared {
            self.items.push(Item {
                source: source.path.clone(),
                target: Target::new(target.clone()),
                kind: Kind::Directory,
                size_bytes: 0,
                date: None,
                is_present: false,
            });
            return Ok(());
        }
        if exists(target) && !target.is_dir() {
            return Err(PlanError::NotDirectory(target.clone()));
        }
        let scan = scan_dir(&source.path, &ScanOptions::default());
        self.add_dirs(&source.path, target, &scan);
        pending.extend(self.add_scan(target, scan));
        if source.is_content {
            self.roots.push(source.path.clone());
        }
        Ok(())
    }

    fn add_dirs(&mut self, source: &Path, target: &Path, scan: &Scan) {
        self.dirs.extend(scan.dirs.iter().map(|dir| PlannedDir {
            source: join(source, dir),
            target: join(target, dir),
        }));
    }

    fn add_scan(&mut self, target: &Path, scan: Scan) -> Vec<Pending> {
        self.hidden += scan.hidden;
        self.symlinks += scan.symlinks;
        self.warnings.extend(scan.warnings);
        let entries = scan.entries.into_iter();
        entries
            .map(|entry| Pending {
                target: target.join(&entry.relative),
                entry,
            })
            .collect()
    }
}

fn find_dates(
    pending: &[Pending],
    options: &PlanOptions,
    on_progress: &(dyn Fn(Progress) + Sync),
) -> Vec<Option<FileDate>> {
    if !options.formats().any(Format::has_date) {
        return vec![None; pending.len()];
    }
    let (done, total) = (AtomicUsize::new(0), pending.len());
    pending
        .par_iter()
        .map(|pending| {
            let date = find_date(&pending.entry.path, pending.entry.modified);
            let done = done.fetch_add(1, Ordering::Relaxed) + 1;
            on_progress(Progress::Dating { done, total });
            date
        })
        .collect()
}

#[cfg(test)]
mod tests;
