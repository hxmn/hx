//! Walking the roots to find candidate directories (ADR-0004, "Walk").

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::model::{Artifact, Warning};
use crate::rules::{RuleSet, VCS_DIRS};

/// How to walk the roots.
#[derive(Debug, Default)]
pub struct ScanOptions {
    /// Also enter hidden directories.
    pub hidden: bool,
    /// Absolute, canonical paths that are never entered.
    pub exclude: Vec<PathBuf>,
}

/// What a walk of the roots found.
#[derive(Debug, Default)]
pub struct Scan {
    /// Canonical roots that were walked, with nested roots removed.
    pub roots: Vec<PathBuf>,
    /// The directories to offer, not yet measured or checked against git.
    pub artifacts: Vec<Artifact>,
    /// Directories that could not be read.
    pub warnings: Vec<Warning>,
}

/// Why nothing was scanned.
#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    /// The root is missing or cannot be examined.
    #[error("cannot scan {}", path.display())]
    InvalidRoot {
        /// The root as it was given.
        path: PathBuf,
        /// What the system reported.
        source: std::io::Error,
    },
    /// The root is not a directory.
    #[error("cannot scan {}: not a directory", path.display())]
    NotADirectory {
        /// The root as it was given.
        path: PathBuf,
    },
}

const NEVER_ENTER: &[&str] = &["node_modules", "site-packages"];

struct Walker<'a> {
    rules: &'a RuleSet,
    options: &'a ScanOptions,
    scan: Scan,
}

impl Walker<'_> {
    fn walk(&mut self, dir: &Path) -> Option<SystemTime> {
        let read = match fs::read_dir(dir) {
            Ok(read) => read,
            Err(err) => {
                self.warn(dir, &err);
                return None;
            }
        };

        let mut subdirs: Vec<(String, PathBuf)> = Vec::new();
        let mut file_names: Vec<String> = Vec::new();
        let mut newest: Option<SystemTime> = None;

        for entry in read {
            let entry = match entry {
                Ok(entry) => entry,
                Err(err) => {
                    self.warn(dir, &err);
                    continue;
                }
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            // Symlinks count as files, never as artifacts: docs/adrs/ADR-0004-clean-artifact-detection-and-safety.md
            let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
            if is_dir {
                subdirs.push((name, entry.path()));
            } else {
                if let Ok(modified) = entry.metadata().and_then(|m| m.modified()) {
                    newest = newest.max(Some(modified));
                }
                file_names.push(name);
            }
        }

        let mut found: Vec<(PathBuf, String, String)> = Vec::new();
        for (name, path) in subdirs {
            if VCS_DIRS.contains(&name.as_str()) {
                continue;
            }
            if let Some(rule) = self.rules.match_dir(&name, &file_names, &path) {
                found.push((path, name, rule.name.clone()));
                continue;
            }
            if NEVER_ENTER.contains(&name.as_str()) {
                continue;
            }
            if name.starts_with('.') && !self.options.hidden {
                continue;
            }
            if self
                .options
                .exclude
                .iter()
                .any(|excluded| excluded == &path)
            {
                continue;
            }
            newest = newest.max(self.walk(&path));
        }

        for (path, dir_name, rule) in found {
            self.scan.artifacts.push(Artifact {
                path,
                dir_name,
                rule,
                project: dir.to_path_buf(),
                last_modified: newest,
                size_bytes: 0,
            });
        }
        newest
    }

    fn warn(&mut self, path: &Path, error: &std::io::Error) {
        self.scan.warnings.push(Warning {
            path: path.to_path_buf(),
            message: error.to_string(),
        });
    }
}

/// The canonical paths of `roots`, sorted, without those inside another one.
///
/// # Errors
///
/// Fails when a root does not exist or is not a directory.
pub fn resolve_roots(roots: &[PathBuf]) -> Result<Vec<PathBuf>, ScanError> {
    let mut canonical: Vec<PathBuf> = Vec::new();
    for root in roots {
        let path = fs::canonicalize(root).map_err(|source| ScanError::InvalidRoot {
            path: root.clone(),
            source,
        })?;
        if !path.is_dir() {
            return Err(ScanError::NotADirectory { path: root.clone() });
        }
        canonical.push(path);
    }
    canonical.sort();
    let mut kept: Vec<PathBuf> = Vec::new();
    for root in canonical {
        if !kept.iter().any(|k| root.starts_with(k)) {
            kept.push(root);
        }
    }
    Ok(kept)
}

/// Finds the artifacts below `roots`. A root that does not exist or is not a
/// directory is an error; unreadable directories below a root become warnings.
///
/// # Errors
///
/// Fails when a root does not exist or is not a directory.
pub fn scan(roots: &[PathBuf], rules: &RuleSet, options: &ScanOptions) -> Result<Scan, ScanError> {
    let roots = resolve_roots(roots)?;
    let mut walker = Walker {
        rules,
        options,
        scan: Scan::default(),
    };
    for root in &roots {
        walker.walk(root);
    }
    walker.scan.roots = roots;
    Ok(walker.scan)
}

#[cfg(test)]
pub(crate) mod tests;
