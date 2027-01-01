use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context;
use hx_dedup::{Dirs, Mode, overlapping_dir};

use crate::cli::usage_error;

/// The same directories in canonical form. A missing directory is a runtime
/// error; overlapping directories, and directories on other file systems with
/// `--mode hardlink`, are usage errors.
pub fn check_dirs(dirs: &Dirs, mode: Mode) -> anyhow::Result<Dirs> {
    let (duplicates, originals) = match dirs {
        Dirs::Single(dir) => return Ok(Dirs::Single(canonicalize_dir(dir)?)),
        Dirs::Separate {
            duplicates,
            originals,
        } => (duplicates, originals),
    };
    let duplicates = canonicalize_dir(duplicates)?;
    let originals = originals
        .iter()
        .map(|dir| canonicalize_dir(dir))
        .collect::<anyhow::Result<Vec<_>>>()?;
    if let Some(original) = overlapping_dir(&duplicates, &originals) {
        usage_error(&format!(
            "--duplicates {} and --originals {} overlap: neither may be inside the other. \
             For duplicates inside one directory, run hx dedup <DIR>",
            duplicates.display(),
            original.display()
        ));
    }
    if mode == Mode::Hardlink {
        check_same_device(&duplicates, &originals)?;
    }
    Ok(Dirs::Separate {
        duplicates,
        originals,
    })
}

fn canonicalize_dir(dir: &Path) -> anyhow::Result<PathBuf> {
    let canonical =
        fs::canonicalize(dir).with_context(|| format!("cannot scan {}", dir.display()))?;
    if !canonical.is_dir() {
        anyhow::bail!("cannot scan {}: not a directory", dir.display());
    }
    Ok(canonical)
}

fn check_same_device(duplicates: &Path, originals: &[PathBuf]) -> anyhow::Result<()> {
    let device = |dir: &Path| -> anyhow::Result<u64> {
        let meta = fs::metadata(dir).with_context(|| format!("cannot scan {}", dir.display()))?;
        Ok(hx_dedup::model::device_and_inode(&meta).0)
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
        let err = canonicalize_dir(&file).unwrap_err().to_string();
        assert!(err.ends_with("not a directory"), "{err}");
        assert!(canonicalize_dir(&tmp.path().join("missing")).is_err());
        assert_eq!(
            canonicalize_dir(tmp.path()).unwrap(),
            fs::canonicalize(tmp.path()).unwrap()
        );
    }
}
