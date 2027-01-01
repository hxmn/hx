//! Carrying out a plan (ADR-0018).

use std::fs::{self, DirBuilder, File, Metadata};
use std::io::{self, ErrorKind};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use hx_core::files::remove_emptied_dirs;

use crate::model::{Action, Item, Kind, Warning};
use crate::place::{place, set_times, temporary_path};
use crate::plan::{Plan, PlannedDir, plan_tree};

/// What happened to one item.
#[derive(Debug)]
pub enum Outcome {
    /// It is at this path now.
    Done(PathBuf),
    /// The same content was there already.
    Skipped,
    /// It was not copied or moved.
    Failed(TransferError),
}

/// Why an item was not copied or moved.
#[derive(Debug, thiserror::Error)]
pub enum TransferError {
    /// The system refused it.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The copy is there, and the source too.
    #[error("copied, but cannot delete the source")]
    SourceStays(#[source] io::Error),
    /// Something took the name of the directory since the plan was made.
    #[error("{} exists now", .0.display())]
    Taken(PathBuf),
    /// Some files of a directory could not be moved to another file system.
    #[error("{count} of its files were not moved, the first is {}", path.display())]
    Incomplete {
        /// How many.
        count: usize,
        /// The first of them.
        path: PathBuf,
        /// What happened to it.
        source: Box<TransferError>,
    },
}

/// What a run did.
#[derive(Debug, Default)]
pub struct Carried {
    /// One for each item of the plan.
    pub outcomes: Vec<Outcome>,
    /// Directories that could not be created.
    pub warnings: Vec<Warning>,
}

/// Does what `plan` says, item by item. Calls `on_item` with the index of each
/// before it starts. A failure does not stop the others.
#[must_use]
pub fn carry_out(plan: &Plan, action: Action, on_item: &dyn Fn(usize)) -> Carried {
    let mut carried = Carried::default();
    let mut created = Vec::new();
    for dir in &plan.dirs {
        match create_dir(dir) {
            Ok(Some(metadata)) => created.push((&dir.target, metadata)),
            Ok(None) => {}
            Err(err) => carried.warnings.push(Warning {
                path: dir.target.clone(),
                message: err.to_string(),
            }),
        }
    }
    for (index, item) in plan.items.iter().enumerate() {
        on_item(index);
        carried.outcomes.push(if item.is_present {
            Outcome::Skipped
        } else {
            match transfer(action, item) {
                Ok(path) => Outcome::Done(path),
                Err(err) => Outcome::Failed(err),
            }
        });
    }
    for (target, metadata) in created.iter().rev() {
        set_times(target, metadata);
        let _ = fs::set_permissions(target, metadata.permissions());
    }
    if action == Action::Move {
        remove_sources(plan, &carried.outcomes);
    }
    carried
}

fn create_dir(dir: &PlannedDir) -> io::Result<Option<Metadata>> {
    if dir.target.is_dir() {
        return Ok(None);
    }
    let metadata = fs::metadata(&dir.source)?;
    // Its files still have to be written: docs/adrs/ADR-0018-copy-and-move.md
    let mode = metadata.permissions().mode() | 0o700;
    DirBuilder::new().mode(mode).create(&dir.target)?;
    Ok(Some(metadata))
}

fn remove_sources(plan: &Plan, outcomes: &[Outcome]) {
    for dir in plan.dirs.iter().rev() {
        if !plan.roots.contains(&dir.source) && dir.target.is_dir() {
            let _ = fs::remove_dir(&dir.source);
        }
    }
    let moved: Vec<PathBuf> = plan
        .items
        .iter()
        .zip(outcomes)
        .filter(|(_, outcome)| matches!(outcome, Outcome::Done(_)))
        .map(|(item, _)| item.source.clone())
        .collect();
    for root in &plan.roots {
        let _ = remove_emptied_dirs(root, &moved);
    }
}

fn transfer(action: Action, item: &Item) -> Result<PathBuf, TransferError> {
    let target = item.target.path();
    let dir = target.parent().unwrap_or(Path::new("/"));
    fs::create_dir_all(dir)?;
    if item.kind == Kind::Directory {
        return move_dir(&item.source, target);
    }
    if action == Action::Move {
        match place(&item.source, &item.target) {
            Err(err) if err.kind() == ErrorKind::CrossesDevices => {}
            result => return Ok(result?),
        }
    }
    let temporary = temporary_path(dir);
    let placed = write_copy(action, item, &temporary)
        .and_then(|()| place(&temporary, &item.target))
        .inspect_err(|_| {
            let _ = fs::remove_file(&temporary);
        })?;
    if action == Action::Move {
        fs::remove_file(&item.source).map_err(TransferError::SourceStays)?;
    }
    Ok(placed)
}

fn write_copy(action: Action, item: &Item, path: &Path) -> io::Result<()> {
    if item.kind == Kind::Symlink {
        return symlink(fs::read_link(&item.source)?, path);
    }
    let metadata = fs::metadata(&item.source)?;
    fs::copy(&item.source, path)?;
    set_times(path, &metadata);
    if action == Action::Move {
        File::open(path)?.sync_all()?;
    }
    Ok(())
}

fn move_dir(source: &Path, target: PathBuf) -> Result<PathBuf, TransferError> {
    if fs::symlink_metadata(&target).is_ok() {
        return Err(TransferError::Taken(target));
    }
    match fs::rename(source, &target) {
        Err(err) if err.kind() == ErrorKind::CrossesDevices => move_files(source, &target)?,
        result => result?,
    }
    Ok(target)
}

fn move_files(source: &Path, target: &Path) -> Result<(), TransferError> {
    let plan = plan_tree(source, target);
    let carried = carry_out(&plan, Action::Move, &|_| {});
    let unread = plan.warnings.into_iter().chain(carried.warnings);
    let mut failures: Vec<(PathBuf, TransferError)> = unread
        .map(|warning| (warning.path, io::Error::other(warning.message).into()))
        .collect();
    for (item, outcome) in plan.items.into_iter().zip(carried.outcomes) {
        if let Outcome::Failed(err) = outcome {
            failures.push((item.source, err));
        }
    }
    let count = failures.len();
    match failures.into_iter().next() {
        None => Ok(()),
        Some((path, source)) => Err(TransferError::Incomplete {
            count,
            path,
            source: Box::new(source),
        }),
    }
}

#[cfg(test)]
mod tests;
