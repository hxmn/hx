//! Commands and files of the system.

use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::{fs, io};

// PATH comes from the user and is never used: docs/adrs/ADR-0009-shuttle-tunnel-and-lock.md
const TOOL_DIRS: [&str; 4] = ["/usr/sbin", "/sbin", "/usr/bin", "/bin"];

/// Why a tool of the system did not do its work.
#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    /// The tool is not installed.
    #[error("{tool} is not in {}{}", TOOL_DIRS.join(", "), package_hint(tool))]
    Missing {
        /// The name of the tool.
        tool: String,
    },
    /// The tool could not be started.
    #[error("cannot run {command}")]
    Start {
        /// The command line.
        command: String,
        /// What the system reported.
        source: io::Error,
    },
    /// The tool ended with an error.
    #[error("{command}: {message}")]
    Failed {
        /// The command line.
        command: String,
        /// What the tool printed.
        message: String,
    },
}

fn package_hint(tool: &str) -> &'static str {
    match tool {
        "nft" => ": install the package nftables",
        "ip" => ": install the package iproute2",
        _ => "",
    }
}

/// What a command printed.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Output {
    /// What it wrote to stdout.
    pub stdout: String,
    /// What it wrote to stderr.
    pub stderr: String,
}

/// Runs tools and touches files. Tests use another one than the lock.
pub trait System {
    /// Runs a tool with `input` on stdin. A tool that is missing or fails is
    /// an error that names it.
    ///
    /// # Errors
    ///
    /// Fails when the tool is missing, cannot be started or ends with an error.
    fn run(&mut self, tool: &str, args: &[&str], input: &str) -> Result<Output, ToolError>;
    /// Whether the tool is installed.
    fn has_tool(&self, tool: &str) -> bool;
    /// The text of a file.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be read.
    fn read(&self, path: &str) -> io::Result<String>;
    /// Replaces the text of a file.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be written.
    fn write(&mut self, path: &str, text: &str) -> io::Result<()>;
    /// The names in a directory; empty when it cannot be read.
    fn list(&self, dir: &str) -> Vec<String>;
}

/// The absolute path of a system tool.
#[must_use]
pub fn find_tool(tool: &str) -> Option<PathBuf> {
    TOOL_DIRS
        .iter()
        .map(|dir| PathBuf::from(dir).join(tool))
        .find(|path| path.is_file())
}

/// A system tool with a clean environment, out of reach of Ctrl-C.
///
/// # Errors
///
/// Fails when the tool is not installed.
pub fn tool_command(tool: &str) -> Result<Command, ToolError> {
    let path = find_tool(tool).ok_or_else(|| ToolError::Missing {
        tool: tool.to_string(),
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

/// Runs a command line whose words are separated by single spaces.
///
/// # Errors
///
/// Fails when the tool is missing, cannot be started or ends with an error.
pub fn run_line(system: &mut dyn System, line: &str) -> Result<(), ToolError> {
    let mut words = line.split(' ');
    let tool = words.next().unwrap_or_default();
    let args: Vec<&str> = words.collect();
    system.run(tool, &args, "").map(drop)
}

/// The machine that hx runs on.
pub struct RealSystem;

impl System for RealSystem {
    fn run(&mut self, tool: &str, args: &[&str], input: &str) -> Result<Output, ToolError> {
        let shown = || format!("{tool} {}", args.join(" "));
        let failed = |source: io::Error| ToolError::Start {
            command: shown(),
            source,
        };
        let mut child = tool_command(tool)?
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(failed)?;
        if let Some(mut stdin) = child.stdin.take() {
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
            Err(ToolError::Failed {
                command: shown(),
                message: result.stderr.trim().to_string(),
            })
        }
    }

    fn has_tool(&self, tool: &str) -> bool {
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
pub(crate) mod fake {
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
        fn run(&mut self, tool: &str, args: &[&str], input: &str) -> Result<Output, ToolError> {
            let line = format!("{tool} {}", args.join(" "));
            self.log.push(line.clone());
            self.inputs.push(input.into());
            if self.fails.iter().any(|start| line.starts_with(start)) {
                return Err(ToolError::Failed {
                    command: line,
                    message: "made to fail".into(),
                });
            }
            let known = self
                .answers
                .iter()
                .find(|(start, _)| line.starts_with(start));
            Ok(known.map_or_default(|(_, output)| output.clone()))
        }

        fn has_tool(&self, tool: &str) -> bool {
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
        let err = err.to_string();
        assert!(err.starts_with("cat /no/such/file: "), "{err}");
        let err = system.run("no-such-tool", &[], "").unwrap_err();
        let err = err.to_string();
        assert!(err.contains("no-such-tool is not in /usr/sbin"), "{err}");
    }
}
