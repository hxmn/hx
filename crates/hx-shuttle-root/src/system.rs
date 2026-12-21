//! The only door to the system: commands and files. Tests put a recording
//! fake in its place.

use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::{fs, io};

/// Where system tools are looked for. `PATH` is never used: it comes from
/// the user.
const TOOL_DIRS: [&str; 4] = ["/usr/sbin", "/sbin", "/usr/bin", "/bin"];

/// What a command printed.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Output {
    pub stdout: String,
    pub stderr: String,
}

pub trait System {
    /// Runs a tool with `input` on stdin. A tool that is missing or fails is
    /// an error that names it.
    fn run(&mut self, tool: &str, args: &[&str], input: &str) -> Result<Output, String>;
    fn has(&self, tool: &str) -> bool;
    fn read(&self, path: &str) -> io::Result<String>;
    fn write(&mut self, path: &str, text: &str) -> io::Result<()>;
    /// The names in a directory; empty when it cannot be read.
    fn list(&self, dir: &str) -> Vec<String>;
}

/// The absolute path of a system tool.
pub fn find_tool(tool: &str) -> Option<PathBuf> {
    TOOL_DIRS
        .iter()
        .map(|dir| PathBuf::from(dir).join(tool))
        .find(|path| path.is_file())
}

/// A system tool with a clean environment, in a process group of its own, so
/// that Ctrl-C does not end it halfway.
pub fn tool_command(tool: &str) -> Result<Command, String> {
    let path = find_tool(tool).ok_or_else(|| {
        let hint = match tool {
            "nft" => ": install the package nftables",
            "ip" => ": install the package iproute2",
            _ => "",
        };
        format!("{tool} is not in {}{hint}", TOOL_DIRS.join(", "))
    })?;
    let mut command = Command::new(path);
    command
        .env_clear()
        .env("LC_ALL", "C")
        .env("PATH", TOOL_DIRS.join(":"))
        .current_dir("/")
        .process_group(0);
    Ok(command)
}

pub struct RealSystem;

impl System for RealSystem {
    fn run(&mut self, tool: &str, args: &[&str], input: &str) -> Result<Output, String> {
        let shown = || format!("{tool} {}", args.join(" "));
        let failed = |err: io::Error| format!("{}: {err}", shown());
        let mut child = tool_command(tool)?
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(failed)?;
        // The inputs are far smaller than a pipe's buffer.
        if let Some(mut stdin) = child.stdin.take() {
            // A tool that does not read its input reports why below.
            let _ = stdin.write_all(input.as_bytes());
        }
        let output = child.wait_with_output().map_err(failed)?;
        let result = Output {
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        };
        if output.status.success() {
            Ok(result)
        } else {
            Err(format!("{}: {}", shown(), result.stderr.trim()))
        }
    }

    fn has(&self, tool: &str) -> bool {
        find_tool(tool).is_some()
    }

    fn read(&self, path: &str) -> io::Result<String> {
        fs::read_to_string(path)
    }

    fn write(&mut self, path: &str, text: &str) -> io::Result<()> {
        fs::write(path, text)
    }

    fn list(&self, dir: &str) -> Vec<String> {
        let Ok(entries) = fs::read_dir(dir) else {
            return Vec::new();
        };
        entries
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .collect()
    }
}

#[cfg(test)]
pub mod fake {
    use super::*;
    use std::collections::HashMap;

    /// Records what is run. `answers` maps the start of a command line to
    /// what it prints; `fails` lists starts of command lines that fail.
    #[derive(Default)]
    pub struct FakeSystem {
        pub log: Vec<String>,
        pub inputs: Vec<String>,
        pub answers: Vec<(String, Output)>,
        pub fails: Vec<String>,
        pub files: HashMap<String, String>,
        pub tools: Vec<String>,
    }

    impl FakeSystem {
        pub fn answer(&mut self, start: &str, stdout: &str, stderr: &str) {
            self.answers.retain(|(known, _)| known != start);
            self.answers.push((
                start.into(),
                Output {
                    stdout: stdout.into(),
                    stderr: stderr.into(),
                },
            ));
        }

        pub fn ran(&self, start: &str) -> bool {
            self.log.iter().any(|line| line.starts_with(start))
        }
    }

    impl System for FakeSystem {
        fn run(&mut self, tool: &str, args: &[&str], input: &str) -> Result<Output, String> {
            let line = format!("{tool} {}", args.join(" "));
            self.log.push(line.clone());
            self.inputs.push(input.into());
            if self.fails.iter().any(|start| line.starts_with(start)) {
                return Err(format!("{line}: made to fail"));
            }
            let known = self
                .answers
                .iter()
                .find(|(start, _)| line.starts_with(start));
            Ok(known.map(|(_, output)| output.clone()).unwrap_or_default())
        }

        fn has(&self, tool: &str) -> bool {
            self.tools.iter().any(|known| known == tool)
        }

        fn read(&self, path: &str) -> io::Result<String> {
            let missing = || io::Error::from(io::ErrorKind::NotFound);
            self.files.get(path).cloned().ok_or_else(missing)
        }

        fn write(&mut self, path: &str, text: &str) -> io::Result<()> {
            self.log.push(format!("write {path} {}", text.trim()));
            self.files.insert(path.into(), text.into());
            Ok(())
        }

        fn list(&self, dir: &str) -> Vec<String> {
            let names = self.files.keys().filter_map(|path| {
                let rest = path.strip_prefix(dir)?.strip_prefix('/')?;
                rest.split('/').next().map(str::to_string)
            });
            names.collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_a_tool_and_reports_failure() {
        let mut system = RealSystem;
        let output = system.run("cat", &[], "text").unwrap();
        assert_eq!(output.stdout, "text");
        let err = system.run("cat", &["/no/such/file"], "").unwrap_err();
        assert!(err.starts_with("cat /no/such/file: "), "{err}");
        let err = system.run("no-such-tool", &[], "").unwrap_err();
        assert!(err.contains("no-such-tool is not in /usr/sbin"), "{err}");
    }
}
