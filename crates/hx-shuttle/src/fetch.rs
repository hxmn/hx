//! The hx binary for the server: this one, a given file, or the release of
//! the same version, downloaded with the system's own tools.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::ssh::bootstrap::{Binary, ServerSystem};

const RELEASES: &str = "https://github.com/hxmn/hx/releases/download";

/// Where the binary comes from.
#[derive(Debug, Clone)]
pub struct Source {
    pub version: String,
    /// `--server-binary`
    pub given: Option<PathBuf>,
    /// This program.
    pub hx: PathBuf,
    /// Downloads are kept here.
    pub cache: Option<PathBuf>,
    /// Directories with curl, tar and a checksum tool.
    pub tools: Vec<PathBuf>,
}

/// The directories that are searched for tools, never `PATH`.
pub fn tool_dirs() -> Vec<PathBuf> {
    ["/usr/bin", "/bin", "/usr/sbin", "/sbin"]
        .map(PathBuf::from)
        .to_vec()
}

/// The release target of this program, if it runs on other machines of the
/// same kind: a build for glibc may not.
fn portable_target() -> Option<&'static str> {
    let portable = cfg!(target_env = "musl") || cfg!(target_os = "macos");
    let target = match (cfg!(target_os = "macos"), cfg!(target_arch = "aarch64")) {
        (true, true) => "aarch64-apple-darwin",
        (true, false) => "x86_64-apple-darwin",
        (false, true) => "aarch64-unknown-linux-musl",
        (false, false) => "x86_64-unknown-linux-musl",
    };
    portable.then_some(target)
}

impl Source {
    /// Finds the binary for the server. Blocks, and may download.
    pub fn find(&self, system: &ServerSystem) -> Result<Binary, String> {
        if let Some(path) = &self.given {
            return self.read(path);
        }
        let target = system.target()?;
        if portable_target() == Some(target) {
            return self.read(&self.hx);
        }
        let cache = self
            .cache
            .as_ref()
            .ok_or("neither HOME nor XDG_CACHE_HOME is set")?;
        let kept = cache
            .join("shuttle")
            .join(format!("v{}-{target}", self.version))
            .join("hx");
        if !kept.is_file() {
            self.download(target, &kept).map_err(|err| {
                format!("cannot get hx for the server: {err}; --server-binary <FILE> avoids this")
            })?;
        }
        self.read(&kept)
    }

    fn read(&self, path: &Path) -> Result<Binary, String> {
        let bytes =
            fs::read(path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        let hash = blake3::hash(&bytes).to_hex();
        Ok(Binary {
            key: format!("{}-{}", self.version, &hash[..16]),
            bytes: bytes.into(),
        })
    }

    fn download(&self, target: &str, kept: &Path) -> Result<(), String> {
        let name = format!("hx-v{}-{target}", self.version);
        let archive = format!("{name}.tar.gz");
        let base = format!("{RELEASES}/v{}", self.version);
        let work = kept.with_extension(format!("new-{}", std::process::id()));
        let result = (|| {
            fs::create_dir_all(&work).map_err(|err| err.to_string())?;
            for file in ["SHA256SUMS", &archive] {
                let url = format!("{base}/{file}");
                let args = [
                    "-fsSL",
                    "--proto",
                    "=https",
                    "--proto-redir",
                    "=https",
                    "-o",
                    file,
                    &url,
                ];
                self.run("curl", &args, &work)?;
            }
            let sums =
                fs::read_to_string(work.join("SHA256SUMS")).map_err(|err| err.to_string())?;
            let expected = checksum_of(&sums, &archive)
                .ok_or_else(|| format!("the release has no {archive}"))?;
            let printed = self
                .run("sha256sum", &[&archive], &work)
                .or_else(|_| self.run("shasum", &["-a", "256", &archive], &work))?;
            if printed.split_whitespace().next() != Some(expected) {
                return Err(format!("{archive} does not match its checksum"));
            }
            let member = format!("{name}/hx");
            self.run("tar", &["-xzf", &archive, &member], &work)?;
            fs::rename(work.join(member), kept).map_err(|err| err.to_string())
        })();
        // Only what this function put there.
        let _ = fs::remove_dir_all(&work);
        result
    }

    /// Runs the tool in `dir` and returns what it prints.
    fn run(&self, tool: &str, args: &[&str], dir: &Path) -> Result<String, String> {
        let path = self
            .tools
            .iter()
            .map(|dir| dir.join(tool))
            .find(|path| path.is_file());
        let path = path.ok_or_else(|| format!("{tool} is not installed"))?;
        let output = Command::new(path)
            .args(args)
            .current_dir(dir)
            .output()
            .map_err(|err| format!("{tool}: {err}"))?;
        if !output.status.success() {
            let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(format!("{tool}: {message}"));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

/// The line of `file` in the output of `sha256sum`.
fn checksum_of<'a>(sums: &'a str, file: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let (sum, name) = line.split_once(char::is_whitespace)?;
        let name = name.trim_start_matches([' ', '*']);
        (name == file && sum.len() == 64).then_some(sum)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const SUM: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    struct Setup {
        tmp: tempfile::TempDir,
        source: Source,
    }

    fn tool(setup: &Setup, name: &str, script: &str) {
        let path = setup.tmp.path().join("tools").join(name);
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Fakes that "download" an archive with the checksum `sum`.
    fn setup(sum: &str) -> Setup {
        let tmp = tempfile::tempdir().unwrap();
        let tools = tmp.path().join("tools");
        fs::create_dir(&tools).unwrap();
        let hx = tmp.path().join("this-hx");
        fs::write(&hx, "this").unwrap();
        let source = Source {
            version: "9.9.9".into(),
            given: None,
            hx,
            cache: Some(tmp.path().join("cache")),
            tools: vec![tools],
        };
        let setup = Setup { tmp, source };
        let name = "hx-v9.9.9-riscv.tar.gz";
        // $7 is the output file.
        let curl = format!(
            "[ \"$7\" = SHA256SUMS ] && echo '{SUM}  {name}' > \"$7\" || echo archive > \"$7\""
        );
        tool(&setup, "curl", &curl);
        tool(&setup, "shasum", &format!("echo '{sum}  file'"));
        tool(
            &setup,
            "tar",
            "mkdir hx-v9.9.9-riscv; echo released > hx-v9.9.9-riscv/hx",
        );
        setup
    }

    fn download(setup: &Setup) -> Result<String, String> {
        let kept = setup.tmp.path().join("cache/shuttle/v9.9.9-riscv/hx");
        setup.source.download("riscv", &kept)?;
        let dir = kept.parent().unwrap();
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1, "leftovers");
        Ok(fs::read_to_string(kept).unwrap())
    }

    #[test]
    fn downloads_a_checked_release() {
        assert_eq!(download(&setup(SUM)).as_deref(), Ok("released\n"));
    }

    #[test]
    fn a_wrong_checksum_is_an_error() {
        let setup = setup(&"b".repeat(64));
        let err = download(&setup).unwrap_err();
        assert!(err.contains("does not match"), "{err}");
        assert!(
            !setup
                .tmp
                .path()
                .join("cache/shuttle/v9.9.9-riscv/hx")
                .exists()
        );
    }

    #[test]
    fn a_missing_tool_is_named() {
        let setup = setup(SUM);
        fs::remove_file(setup.tmp.path().join("tools/curl")).unwrap();
        assert_eq!(download(&setup).unwrap_err(), "curl is not installed");
    }

    #[test]
    fn a_given_file_wins() {
        let mut setup = setup(SUM);
        let given = setup.tmp.path().join("given");
        fs::write(&given, "given").unwrap();
        setup.source.given = Some(given);
        let system = ServerSystem {
            os: "Plan9".into(),
            machine: "mips".into(),
        };
        let binary = setup.source.find(&system).unwrap();
        assert_eq!(&binary.bytes[..], b"given");
        assert!(binary.key.starts_with("9.9.9-") && binary.key.len() == 22);
    }

    #[test]
    fn checksums_are_found_by_name() {
        let sums = format!("{SUM}  other.tar.gz\n{SUM} *hx.tar.gz\nshort  bad.tar.gz\n");
        assert_eq!(checksum_of(&sums, "hx.tar.gz"), Some(SUM));
        assert_eq!(checksum_of(&sums, "bad.tar.gz"), None);
        assert_eq!(checksum_of(&sums, "x.tar.gz"), None);
    }
}
