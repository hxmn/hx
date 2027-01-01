//! File names in two parts, and the counter between them.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// A file name before and after its last dot. A name that starts with its only
/// dot, such as `.bashrc`, has no extension.
#[must_use]
pub fn split_name(name: &OsStr) -> (&OsStr, Option<&OsStr>) {
    let path = Path::new(name);
    match (path.file_stem(), path.extension()) {
        (Some(stem), Some(extension)) if !is_dots(stem) => (stem, Some(extension)),
        _ => (name, None),
    }
}

fn is_dots(text: &OsStr) -> bool {
    text.as_encoded_bytes().iter().all(|&byte| byte == b'.')
}

/// The path an item gets: the one it should have, and a counter if that is
/// taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    base: PathBuf,
    counter: usize,
}

impl Target {
    /// The path `base` itself.
    #[must_use]
    pub fn new(base: PathBuf) -> Self {
        Self { base, counter: 0 }
    }

    /// The same path with the next counter.
    #[must_use]
    pub fn into_next(self) -> Self {
        Self {
            counter: self.counter + 1,
            ..self
        }
    }

    /// `dir/IMG_1.jpg`, or `dir/IMG_1-2.jpg` with the counter 2.
    #[must_use]
    pub fn path(&self) -> PathBuf {
        let name = match self.base.file_name() {
            Some(name) if self.counter > 0 => name,
            _ => return self.base.clone(),
        };
        let (stem, extension) = split_name(name);
        let mut numbered = OsString::from(stem);
        numbered.push(format!("-{}", self.counter));
        if let Some(extension) = extension {
            numbered.push(".");
            numbered.push(extension);
        }
        self.base.with_file_name(numbered)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(name: &str) -> (&str, Option<&str>) {
        let (stem, extension) = split_name(OsStr::new(name));
        (stem.to_str().unwrap(), extension.and_then(OsStr::to_str))
    }

    #[test]
    fn a_name_is_split_at_its_last_dot() {
        assert_eq!(split("IMG_1.JPG"), ("IMG_1", Some("JPG")));
        assert_eq!(split("a.tar.gz"), ("a.tar", Some("gz")));
        assert_eq!(split("README"), ("README", None));
        assert_eq!(split(".bashrc"), (".bashrc", None));
        assert_eq!(split("...rc"), ("...rc", None));
        assert_eq!(split("end."), ("end", Some("")));
    }

    #[test]
    fn a_counter_goes_before_the_extension() {
        let second = |path: &str| Target::new(PathBuf::from(path)).into_next().path();
        assert_eq!(Target::new("/d/a.jpg".into()).path(), Path::new("/d/a.jpg"));
        assert_eq!(second("/d/a.jpg"), Path::new("/d/a-1.jpg"));
        assert_eq!(second("/d/README"), Path::new("/d/README-1"));
        assert_eq!(second("/d/.env"), Path::new("/d/.env-1"));
        assert_eq!(
            Target::new("/d/a.jpg".into())
                .into_next()
                .into_next()
                .path(),
            Path::new("/d/a-2.jpg")
        );
    }
}
