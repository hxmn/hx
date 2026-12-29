use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::Context;
use hx_shuttle::session::{self, Ending, SessionCommand, SessionOptions};
use hx_shuttle::ssh::Destination;
use hx_shuttle_root::journal::Journal;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;

use super::{plain, tui};

const DISPLAY_TIMEOUT: Duration = Duration::from_secs(1);

/// Whether the user pressed Ctrl-C, which decides about the exit code.
#[derive(Clone, Default)]
pub struct Interrupted(Arc<AtomicBool>);

impl Interrupted {
    pub fn set(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    fn is_set(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Runs the session, shows what happens, and turns its end into an exit
/// code.
pub async fn run_tunnel(options: SessionOptions, tui: bool) -> anyhow::Result<ExitCode> {
    let start = Instant::now();
    let (events, mut queue) = mpsc::unbounded_channel();
    let (commands, wishes) = mpsc::unbounded_channel();
    let interrupted = Interrupted::default();
    tokio::spawn(quit_on_signal(commands.clone(), interrupted.clone()));
    let host = options.server.destination.clone();
    let last_command = options.exec.clone().filter(|_| options.policy.restore);
    let (shown, all_shown) = oneshot::channel();
    if tui {
        let show = tui::Display {
            host: host.to_string(),
            counters: Arc::clone(&options.counters),
            events: queue,
            commands,
            interrupted: interrupted.clone(),
            start,
        };
        std::thread::spawn(move || {
            tui::show(show);
            let _ = shown.send(());
        });
    } else {
        tokio::spawn(async move {
            while let Some(event) = queue.recv().await {
                plain::print_event(start.elapsed(), &event);
            }
            let _ = shown.send(());
        });
    }
    let result = session::run_session(options, events, wishes).await;
    // A display without a terminal may never return: docs/adrs/ADR-0009-shuttle-tunnel-and-lock.md
    let _ = timeout(DISPLAY_TIMEOUT, all_shown).await;
    let quit_code = if interrupted.is_set() {
        ExitCode::from(130)
    } else {
        ExitCode::SUCCESS
    };
    let broken = matches!(&result, Ok(report) if matches!(report.ending, Ending::Broken(_)));
    if !broken && let Ok(Some(state)) = Journal::default().read() {
        plain::print_note(&format!(
            "the machine is still locked for {}: run hx shuttle --unlock to open it",
            state.host
        ));
    }
    let report = match result {
        Ok(report) => report,
        Err(_) if interrupted.is_set() => return Ok(quit_code),
        Err(err) => return Err(err.into()),
    };
    if let (Ending::Dead(reason), Some(command)) = (&report.ending, &last_command)
        && let Err(err) = run_command(command, &host, reason).await
    {
        plain::print_note(&format!("--exec: {err:#}"));
    }
    let _ = io::stdout().write_all(plain::summary_text(&report).as_bytes());
    match report.ending {
        Ending::Quit => Ok(quit_code),
        Ending::Dead(reason) => Err(anyhow::anyhow!("the connection died: {reason}")),
        Ending::Broken(message) => Err(anyhow::Error::msg(message)),
    }
}

async fn run_command(command: &str, host: &Destination, reason: &str) -> anyhow::Result<()> {
    let mut child = session::start_command(command, host, reason, true)?;
    let status = child.wait().await.context("cannot wait for the command")?;
    anyhow::ensure!(status.success(), "the command ended with {status}");
    Ok(())
}

async fn quit_on_signal(commands: mpsc::UnboundedSender<SessionCommand>, interrupted: Interrupted) {
    let signals = (
        signal(SignalKind::interrupt()),
        signal(SignalKind::terminate()),
        signal(SignalKind::hangup()),
    );
    let (Ok(mut interrupt), Ok(mut terminate), Ok(mut hangup)) = signals else {
        return;
    };
    tokio::select! {
        _ = interrupt.recv() => interrupted.set(),
        _ = terminate.recv() => {}
        _ = hangup.recv() => {}
    }
    let _ = commands.send(SessionCommand::Quit);
}
