//! The part of `hx disk-info` that runs as root, and how it gets there
//! (ADR-0016).

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context;
use hx_disk_info::inspect::{SUBCOMMAND, is_root};
use hx_disk_info::{Inspection, Progress, Request, inspect};
use serde::{Deserialize, Serialize};

use super::progress_message;
use crate::ui::mode::is_interactive;
use crate::ui::output::Output;

const NOT_FOR_PEOPLE: &str = "this subcommand is started by hx disk-info";
const HELPER_LIMIT: Duration = Duration::from_secs(5);
const WORKING: &str = "Asking the drives…";

// A variable is ignored by a sudo that does not know it: docs/specs/SPEC-0002-ssh.md
const SUDO_PROMPT: (&str, &str) = ("SUDO_PROMPT", "sudo password, to examine the disk: ");

#[derive(Debug, Serialize, Deserialize)]
enum Message {
    Started,
    Progress(Progress),
    Done(Box<Inspection>),
}

/// How hx gets at what only root may see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// hx is root already.
    Root,
    /// A helper that `sudo` starts.
    Sudo,
    /// Not at all: the user passed `--no-sudo`.
    Declined,
    /// Not at all: `sudo` needs a password, and nobody can be asked for it.
    Locked,
}

/// Finds out how to become root, without asking for a password.
pub fn find_access(no_sudo: bool) -> Access {
    if is_root() {
        Access::Root
    } else if no_sudo {
        Access::Declined
    } else if is_interactive() || is_sudo_free() {
        Access::Sudo
    } else {
        Access::Locked
    }
}

/// Answers `request` here, or in a helper that runs as root.
pub fn run_inspection(
    request: &Request,
    access: Access,
    output: Output,
) -> anyhow::Result<Inspection> {
    if access != Access::Sudo {
        let spinner = output.start_spinner(WORKING.to_string());
        let inspection = inspect(request, &mut |progress| {
            spinner.set_message(progress_message(&progress));
        });
        spinner.finish_and_clear();
        return Ok(inspection);
    }
    run_as_root(request, is_interactive(), output)
        .context("cannot examine the disk as root; pass --no-sudo to see what is possible without")
}

fn run_as_root(request: &Request, interactive: bool, output: Output) -> anyhow::Result<Inspection> {
    let hx = std::env::current_exe().context("cannot find the hx program")?;
    let mut child = sudo(interactive)
        .arg("--")
        .arg(hx)
        .arg(SUBCOMMAND)
        .arg(serde_json::to_string(request)?)
        .stdout(Stdio::piped())
        .spawn()
        .context("cannot run sudo")?;
    let stdout = child.stdout.take().context("the helper has no output")?;
    let mut spinner = None;
    let mut inspection = None;
    for line in BufReader::new(stdout).lines() {
        let message = serde_json::from_str(&line.context("cannot read from the helper")?);
        match message.context("cannot understand the helper")? {
            Message::Started => spinner = Some(output.start_spinner(WORKING.to_string())),
            Message::Progress(progress) => {
                if let Some(spinner) = &spinner {
                    spinner.set_message(progress_message(&progress));
                }
            }
            Message::Done(result) => {
                inspection = Some(*result);
                break;
            }
        }
    }
    if let Some(spinner) = spinner {
        spinner.finish_and_clear();
    }
    if let Some(inspection) = inspection {
        leave_helper(&mut child);
        return Ok(inspection);
    }
    let status = child.wait().context("cannot wait for sudo")?;
    anyhow::bail!("sudo ended with {status}")
}

fn leave_helper(child: &mut Child) {
    // A helper whose read hangs cannot end: docs/adrs/ADR-0016-disk-info-sources-root-and-tests.md
    let end = Instant::now() + HELPER_LIMIT;
    while matches!(child.try_wait(), Ok(None)) && Instant::now() < end {
        thread::sleep(Duration::from_millis(5));
    }
}

fn sudo(interactive: bool) -> Command {
    let mut command = Command::new("sudo");
    command.env(SUDO_PROMPT.0, SUDO_PROMPT.1);
    if !interactive {
        command.arg("-n");
    }
    command
}

fn is_sudo_free() -> bool {
    let status = sudo(false)
        .arg("true")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    // Without sudo there is nothing to ask, and starting it names the reason: docs/adrs/ADR-0016-disk-info-sources-root-and-tests.md
    status.map_or(true, |status| status.success())
}

/// Runs the helper. `None` when `args` do not name it.
pub fn dispatch(args: &[OsString]) -> Option<anyhow::Result<()>> {
    let (name, args) = args.split_first()?;
    (name == SUBCOMMAND).then(|| answer(args))
}

fn answer(args: &[OsString]) -> anyhow::Result<()> {
    let [request] = args else {
        anyhow::bail!(NOT_FOR_PEOPLE);
    };
    let request = request.to_str().context(NOT_FOR_PEOPLE)?;
    let request: Request = serde_json::from_str(request).context(NOT_FOR_PEOPLE)?;
    send(&Message::Started)?;
    let inspection = inspect(&request, &mut |progress| {
        if send(&Message::Progress(progress)).is_err() {
            // hx is gone, so nobody waits for the rest: docs/adrs/ADR-0016-disk-info-sources-root-and-tests.md
            std::process::exit(1);
        }
    });
    send(&Message::Done(Box::new(inspection)))
}

fn send(message: &Message) -> anyhow::Result<()> {
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{}", serde_json::to_string(message)?)?;
    stdout.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_request_is_answered() {
        let run = |args: &[&str]| {
            let args: Vec<OsString> = args.iter().map(OsString::from).collect();
            dispatch(&args)
        };
        assert!(run(&[]).is_none());
        assert!(run(&["disk-info", "/dev/sda"]).is_none());
        for args in [&[SUBCOMMAND][..], &[SUBCOMMAND, "/dev/sda"]] {
            let error = run(args).unwrap().unwrap_err();
            assert_eq!(error.to_string(), NOT_FOR_PEOPLE);
        }
    }

    #[test]
    fn a_message_survives_the_way_through_the_pipe() {
        let line = serde_json::to_string(&Message::Done(Box::default())).unwrap();
        assert!(matches!(
            serde_json::from_str(&line).unwrap(),
            Message::Done(inspection) if *inspection == Inspection::default()
        ));
    }
}
