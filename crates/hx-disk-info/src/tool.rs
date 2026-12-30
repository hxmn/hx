//! Running the programs that know more than the system tells.

use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

// A fixed list, because root runs them: docs/adrs/ADR-0016-disk-info-sources-root-and-tests.md
const TOOL_DIRS: &[&str] = &[
    "/usr/sbin",
    "/usr/bin",
    "/sbin",
    "/bin",
    "/usr/local/sbin",
    "/usr/local/bin",
    "/opt/homebrew/sbin",
    "/opt/homebrew/bin",
    "/home/linuxbrew/.linuxbrew/sbin",
    "/home/linuxbrew/.linuxbrew/bin",
    "/run/current-system/sw/bin",
];

// Why these limits: docs/adrs/ADR-0016-disk-info-sources-root-and-tests.md
const TOOL_LIMIT: Duration = Duration::from_mins(2);
const POLL: Duration = Duration::from_millis(5);

pub fn find_tool(name: &str) -> Option<PathBuf> {
    let mut candidates = TOOL_DIRS.iter().map(|dir| Path::new(dir).join(name));
    candidates.find(|path| path.is_file())
}

pub fn run_tool(tool: &Path, args: &[&str]) -> io::Result<Output> {
    let mut command = Command::new(tool);
    run_command(command.args(args).env("LC_ALL", "C"), TOOL_LIMIT)
}

fn run_command(command: &mut Command, limit: Duration) -> io::Result<Output> {
    let end = Instant::now() + limit;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let result = finish(&mut child, end);
    if result.is_err() {
        // Not waited for, it may never end: docs/specs/SPEC-0008-disks.md
        child.kill().ok();
    }
    result
}

fn finish(child: &mut Child, end: Instant) -> io::Result<Output> {
    let stdout = child.stdout.take().map(read_pipe);
    let stderr = child.stderr.take().map(read_pipe);
    let receive = |pipe: Option<Receiver<io::Result<Vec<u8>>>>| {
        let left = end.saturating_duration_since(Instant::now());
        let output = pipe.and_then(|pipe| pipe.recv_timeout(left).ok());
        output.unwrap_or_else(|| Err(no_answer()))
    };
    Ok(Output {
        stdout: receive(stdout)?,
        stderr: receive(stderr)?,
        status: wait_until(child, end)?,
    })
}

fn read_pipe(mut pipe: impl Read + Send + 'static) -> Receiver<io::Result<Vec<u8>>> {
    let (sender, receiver) = channel();
    thread::spawn(move || {
        let mut output = Vec::new();
        let result = pipe.read_to_end(&mut output).map(|_| output);
        sender.send(result).ok();
    });
    receiver
}

fn wait_until(child: &mut Child, end: Instant) -> io::Result<ExitStatus> {
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if Instant::now() >= end {
            return Err(no_answer());
        }
        thread::sleep(POLL);
    }
}

fn no_answer() -> io::Error {
    io::Error::new(ErrorKind::TimedOut, "it did not end in time")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(script: &str, limit: Duration) -> io::Result<Output> {
        run_command(Command::new("sh").args(["-c", script]), limit)
    }

    #[test]
    fn a_program_that_ends_gives_all_its_output() {
        let script = "head -c 300000 /dev/zero; echo no >&2; exit 3";
        let output = run(script, Duration::from_secs(30)).unwrap();
        assert_eq!(output.stdout.len(), 300_000);
        assert_eq!(output.stderr, b"no\n");
        assert_eq!(output.status.code(), Some(3));
    }

    #[test]
    fn a_program_that_hangs_is_given_up() {
        let start = Instant::now();
        for script in ["sleep 30", "exec >&- 2>&-; sleep 30"] {
            let error = run(script, Duration::from_millis(100)).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::TimedOut);
        }
        assert!(start.elapsed() < Duration::from_secs(20));
    }
}
