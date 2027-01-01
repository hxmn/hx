//! Giving each file a target that is free (ADR-0018).

use std::collections::HashMap;
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use hx_core::files::has_same_content;

use crate::model::{FileDate, Item, Kind};
use crate::name::Target;
use crate::plan::PlanOptions;
use crate::scan::Entry;

pub(crate) struct Pending {
    pub(crate) entry: Entry,
    pub(crate) target: PathBuf,
}

pub(crate) fn formatted_target(
    pending: &Pending,
    date: Option<FileDate>,
    options: &PlanOptions,
    destination: &Path,
) -> PathBuf {
    let time = date.map(|date| date.time);
    let (Some(dir), Some(name)) = (pending.target.parent(), pending.target.file_name()) else {
        return pending.target.clone();
    };
    let dir = match options.dir_format {
        Some(format) => join(destination, &format.dir(name, time)),
        None => dir.to_path_buf(),
    };
    match options.name_format {
        Some(format) => dir.join(format.file_name(name, time)),
        None => dir.join(name),
    }
}

#[derive(Default)]
pub(crate) struct Planner {
    pub(crate) items: Vec<Item>,
    taken: HashMap<PathBuf, usize>,
}

impl Planner {
    pub(crate) fn place(&mut self, entry: Entry, base: PathBuf, date: Option<FileDate>) {
        let mut target = Target::new(base);
        let is_present = loop {
            let path = target.path();
            let taken = self.taken.get(&path);
            if let Some(other) = taken.and_then(|&index| self.items.get(index)) {
                if other.kind == entry.kind && has_same(&entry, &other.source) {
                    break true;
                }
            } else if let Ok(metadata) = fs::symlink_metadata(&path) {
                let is_same_kind = match entry.kind {
                    Kind::File => metadata.is_file(),
                    Kind::Symlink => metadata.is_symlink(),
                    Kind::Directory => false,
                };
                if is_same_kind && has_same(&entry, &path) {
                    break true;
                }
            } else {
                self.taken.insert(path, self.items.len());
                break false;
            }
            target = target.into_next();
        };
        self.items.push(Item {
            source: entry.path,
            target,
            kind: entry.kind,
            size_bytes: entry.size_bytes,
            date,
            is_present,
        });
    }
}

fn has_same(entry: &Entry, other: &Path) -> bool {
    let compare = || -> io::Result<bool> {
        if entry.kind == Kind::Symlink {
            return Ok(fs::read_link(&entry.path)? == fs::read_link(other)?);
        }
        let other_metadata = fs::metadata(other)?;
        if other_metadata.len() != entry.size_bytes {
            return Ok(false);
        }
        let metadata = fs::metadata(&entry.path)?;
        let is_same_file =
            (metadata.dev(), metadata.ino()) == (other_metadata.dev(), other_metadata.ino());
        Ok(is_same_file || has_same_content(&entry.path, other)?)
    };
    compare().unwrap_or(false)
}

pub(crate) fn join(dir: &Path, relative: &Path) -> PathBuf {
    if relative == Path::new("") {
        dir.to_path_buf()
    } else {
        dir.join(relative)
    }
}
