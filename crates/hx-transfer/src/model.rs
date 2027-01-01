//! The values `hx copy` and `hx move` work with.

use std::path::PathBuf;

use chrono::NaiveDateTime;

use crate::name::Target;

/// What happens to the sources.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// They stay.
    Copy,
    /// They are gone afterwards.
    Move,
}

/// What an item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A regular file.
    File,
    /// A symbolic link, which is transferred itself.
    Symlink,
    /// A directory that is moved with everything in it.
    Directory,
}

impl Kind {
    /// Every kind.
    pub const ALL: [Kind; 3] = [Kind::File, Kind::Symlink, Kind::Directory];

    /// The name used in reports.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Kind::File => "file",
            Kind::Symlink => "symlink",
            Kind::Directory => "directory",
        }
    }
}

/// Where the date of a file comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateSource {
    /// The photo or video itself.
    Metadata,
    /// The name of the file.
    FileName,
    /// The time of the last modification.
    Modified,
}

impl DateSource {
    /// Every source, the best one first.
    pub const ALL: [DateSource; 3] = [
        DateSource::Metadata,
        DateSource::FileName,
        DateSource::Modified,
    ];

    /// The name used in listings and reports.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            DateSource::Metadata => "metadata",
            DateSource::FileName => "file_name",
            DateSource::Modified => "modified",
        }
    }
}

/// The date of a file, as a clock on the wall showed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileDate {
    /// Date and time without a time zone.
    pub time: NaiveDateTime,
    /// Where it comes from.
    pub source: DateSource,
}

/// One file, symlink or whole directory, and where it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// What is copied or moved.
    pub source: PathBuf,
    /// The path it gets.
    pub target: Target,
    /// What it is.
    pub kind: Kind,
    /// Length of a file; 0 for everything else.
    pub size_bytes: u64,
    /// The date, if a format asks for one.
    pub date: Option<FileDate>,
    /// Whether the target already has the same content, or will have it from
    /// an earlier item. Nothing is done then.
    pub is_present: bool,
}

/// Something that could not be read or handled; it is left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    /// The file or directory.
    pub path: PathBuf,
    /// What went wrong.
    pub message: String,
}
