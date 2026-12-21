//! `hx shuttle` while it runs: the session, its display, signals and the
//! exit code.

use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use hx_shuttle::session::{self, Command, Ending, Options};
use hx_shuttle::ssh::Destination;
use hx_shuttle_root::journal::Journal;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;

use super::{plain, tui};

/// How long the display may take to finish after the session.
const LAST_WORDS: Duration = Duration::from_secs(1);

/// Whether the user pressed Ctrl-C, which decides about the exit code.
#[derive(Clone, Default)]
pub struct Interrupted(Arc<AtomicBool>);

impl Interrupted {
    pub fn set(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    fn get(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Runs the session, shows what happens, and turns its end into an exit
/// code.
pub async fn tunnel(options: Options, tui: bool) -> Result<ExitCode, String> {
    let start = Instant::now();
    let (events, mut queue) = mpsc::unbounded_channel();
    let (commands, wishes) = mpsc::unbounded_channel();
    let interrupted = Interrupted::default();
    tokio::spawn(wait_for_signals(commands.clone(), interrupted.clone()));
    let host = options.server.destination.clone();
    let last_command = options.exec.clone().filter(|_| options.policy.restore);
    let (shown, all_shown) = oneshot::channel();
    if tui {
        let show = tui::Show {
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
                plain::print(start.elapsed(), &event);
            }
            let _ = shown.send(());
        });
    }
    let result = session::run(options, events, wishes).await;
    // The session has dropped its end, so this shows the rest and ends.
    // crossterm never returns once its terminal is gone, so do not insist.
    let _ = timeout(LAST_WORDS, all_shown).await;
    let quit_code = if interrupted.get() {
        ExitCode::from(130)
    } else {
        ExitCode::SUCCESS
    };
    // Resuming after a crash may end before the lock is taken over.
    let broken = matches!(&result, Ok(report) if matches!(report.ending, Ending::Broken(_)));
    if !broken && let Ok(Some(state)) = Journal::default().read() {
        plain::note(&format!(
            "the machine is still locked for {}: run hx shuttle --unlock to open it",
            state.host
        ));
    }
    let report = match result {
        Ok(report) => report,
        // Ctrl-C reaches ssh and sudo too, and they may fail first.
        Err(_) if interrupted.get() => return Ok(quit_code),
        Err(message) => return Err(message),
    };
    if let (Ending::Dead(reason), Some(command)) = (&report.ending, &last_command)
        && let Err(err) = run_to_its_end(command, &host, reason).await
    {
        plain::note(&format!("--exec: {err}"));
    }
    // A closed terminal is no reason to panic.
    let _ = io::stdout().write_all(plain::summary(&report).as_bytes());
    match report.ending {
        Ending::Quit => Ok(quit_code),
        Ending::Dead(reason) => Err(format!("the connection died: {reason}")),
        Ending::Broken(message) => Err(message),
    }
}

/// Runs the command of `--exec` after `--restore` has opened the network.
async fn run_to_its_end(command: &str, host: &Destination, reason: &str) -> Result<(), String> {
    let mut child = session::start_command(command, host, reason, true)?;
    let status = child.wait().await.map_err(|err| err.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("the command ended with {status}"))
    }
}

/// Asks the session to stop at the first signal. Later signals change
/// nothing: the network is being restored.
async fn wait_for_signals(commands: mpsc::UnboundedSender<Command>, interrupted: Interrupted) {
    let signals = (
        signal(SignalKind::interrupt()),
        signal(SignalKind::terminate()),
        signal(SignalKind::hangup()),
    );
    let (Ok(mut interrupt), Ok(mut terminate), Ok(mut hangup)) = signals else {
        // Without handlers the signals end hx, and the root helper keeps to
        // its policy.
        return;
    };
    tokio::select! {
        _ = interrupt.recv() => interrupted.set(),
        _ = terminate.recv() => {}
        _ = hangup.recv() => {}
    }
    let _ = commands.send(Command::Quit);
}
