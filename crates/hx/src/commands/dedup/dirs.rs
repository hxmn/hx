//! Checking the directories `hx dedup` works on (ADR-0008).

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context;
use hx_dedup::{Mode, overlapping};

use crate::cli::usage_error;

/// The canonical duplicates and originals directories. A missing directory
/// is a runtime error; overlapping directories, and directories on other
/// file systems with `--mode hardlink`, are usage errors.
pub fn check(
    duplicates: &Path,
    originals: &[PathBuf],
    mode: Mode,
) -> anyhow::Result<(PathBuf, Vec<PathBuf>)> {
    let duplicates = directory(duplicates)?;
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
    if mode == Mode::Hardlink {
        check_same_device(&duplicates, &originals)?;
    }
    Ok((duplicates, originals))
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

#[cfg(test)]
mod tests {
    use super::*;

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
