//! Permanent removal of a confirmed artifact directory (ADR-0005).

use std::fs;
use std::path::PathBuf;

use crate::model::Artifact;

/// Why a directory was not deleted, or not completely.
#[derive(Debug, thiserror::Error)]
pub enum DeleteError {
    /// The artifact was replaced by a file or a symlink since the scan.
    #[error("{} is no longer a directory", .0.display())]
    NotADirectory(PathBuf),
    /// The directory cannot be examined or removed.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Removes the artifact directory recursively, after checking once more that
/// it is a real directory and not a symlink.
///
/// # Errors
///
/// Fails when the path is not a directory any more, or when something in it
/// cannot be removed. In the second case part of it may already be gone.
pub fn delete(artifact: &Artifact) -> Result<(), DeleteError> {
    let meta = fs::symlink_metadata(&artifact.path)?;
    if !meta.is_dir() {
        return Err(DeleteError::NotADirectory(artifact.path.clone()));
    }
    fs::remove_dir_all(&artifact.path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn artifact(path: &Path) -> Artifact {
        Artifact {
            path: path.to_path_buf(),
            dir_name: path.file_name().unwrap().to_string_lossy().into_owned(),
            rule: "test".into(),
            project: path.parent().unwrap().to_path_buf(),
            last_modified: None,
            size_bytes: 0,
        }
    }

    #[test]
    fn deletes_directory_and_keeps_parent() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("p/target");
        fs::create_dir_all(target.join("debug/deps")).unwrap();
        fs::write(target.join("debug/deps/x.o"), b"x").unwrap();
        fs::write(tmp.path().join("p/Cargo.toml"), b"x").unwrap();

        delete(&artifact(&target)).unwrap();
        assert!(!target.exists());
        assert!(tmp.path().join("p/Cargo.toml").exists());
    }

    #[test]
    fn missing_path_is_error() {
        let tmp = tempfile::tempdir().unwrap();
        let err = delete(&artifact(&tmp.path().join("gone"))).unwrap_err();
        assert!(matches!(err, DeleteError::Io(_)), "{err:?}");
    }

    #[cfg(unix)]
    #[test]
    fn symlink_is_not_followed() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real");
        fs::create_dir_all(&real).unwrap();
        fs::write(real.join("keep.txt"), b"x").unwrap();
        let link = tmp.path().join("p/target");
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let err = delete(&artifact(&link)).unwrap_err();
        assert!(matches!(err, DeleteError::NotADirectory(_)), "{err:?}");
        assert!(real.join("keep.txt").exists());
    }
}
