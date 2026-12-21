//! `hx shuttle`: checks what can be checked, then runs the session of plan
//! US-04.

pub mod hidden;
mod plain;

use std::env;
use std::ffi::OsStr;
use std::io::{self, Write};
use std::net::SocketAddrV4;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use hx_shuttle::fetch::{Source, tool_dirs};
use hx_shuttle::link::Server;
use hx_shuttle::preflight::{self, Previous};
use hx_shuttle::session::{self, Ending, Options};
use hx_shuttle::ssh::Destination;
use hx_shuttle::{ShuttleConfig, config, root};
use hx_shuttle_root::device::SAMPLE_NAME;
use hx_shuttle_root::journal::Journal;
use hx_shuttle_root::lock::{Os, Tunnel, describe};
use hx_shuttle_root::network::{connected, free_tunnel_net, look};
use hx_shuttle_root::policy::{Openings, Policy, not_private};
use hx_shuttle_root::system::RealSystem;
use tokio::runtime::Runtime;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::{mpsc, oneshot};

use crate::cli::{ShuttleArgs, usage_error};
use crate::config::Config;
use crate::ui::mode::all_terminals;

pub fn run(args: &ShuttleArgs, config: &Config) -> anyhow::Result<ExitCode> {
    if preflight::under_sudo() {
        usage_error("run hx shuttle without sudo: it asks for sudo when it needs it");
    }
    let hx = env::current_exe()?;
    let runtime = Runtime::new()?;
    let interactive = all_terminals();
    if args.unlock {
        return unlock(&runtime, &hx, interactive);
    }
    start(args, &config.shuttle, &runtime, hx, interactive).map_err(anyhow::Error::msg)
}

fn unlock(runtime: &Runtime, hx: &Path, interactive: bool) -> anyhow::Result<ExitCode> {
    match preflight::previous(&Journal::default(), "")? {
        Previous::Nothing => println!("Nothing to unlock."),
        Previous::Running => anyhow::bail!("hx shuttle is running: quit it instead"),
        Previous::Resume(_) | Previous::Other(_) => {
            require_sudo(runtime, interactive);
            runtime
                .block_on(root::unlock(hx, interactive))
                .map_err(anyhow::Error::msg)?;
            println!("Unlocked: the network is as before.");
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Without a terminal nothing may ask, so `sudo` must work without asking.
fn require_sudo(runtime: &Runtime, interactive: bool) {
    if !interactive && !runtime.block_on(root::sudo_is_free()) {
        usage_error("sudo would ask for a password: run hx shuttle in a terminal");
    }
}

fn start(
    args: &ShuttleArgs,
    config: &ShuttleConfig,
    runtime: &Runtime,
    hx: PathBuf,
    interactive: bool,
) -> Result<ExitCode, String> {
    let destination = destination(args, config)?;
    let mut policy = Policy {
        // Replaced by the pinned address below.
        server: SocketAddrV4::new([0, 0, 0, 0].into(), 0),
        lan: args.lan || config.lan,
        exclude: [&args.exclude[..], &config.exclude].concat(),
        restore: args.restore,
    };
    let (addresses, routes) = look(&mut RealSystem)?;
    let networks = connected(&addresses);

    let mut pinned = None;
    if !args.dry_run {
        let openings = Openings::new(&policy, &networks);
        let session = env::var("SSH_CONNECTION").ok();
        preflight::check_ssh_session(session.as_deref(), &openings)
            .unwrap_or_else(|message| usage_error(&message));
        let previous = preflight::previous(&Journal::default(), &destination.to_string());
        match previous.map_err(|err| format!("cannot read what an earlier run left: {err}"))? {
            Previous::Nothing => {}
            Previous::Resume(server) => pinned = Some(server),
            Previous::Other(host) => usage_error(&format!(
                "a crashed run left this machine locked for {host}: run hx shuttle --unlock first"
            )),
            Previous::Running => return Err("hx shuttle is already running".into()),
        }
        require_sudo(runtime, interactive);
    }

    let ssh = preflight::ssh_config(&destination)?.unwrap_or_else(|message| usage_error(&message));
    policy.server = match pinned {
        // There is no DNS under the old lock, and only this address answers.
        Some(server) => server,
        None => {
            let server = preflight::resolve(&ssh)?;
            preflight::check_route(&mut RealSystem, *server.ip())?;
            server
        }
    };
    policy
        .check()
        .unwrap_or_else(|message| usage_error(&message));
    let openings = Openings::new(&policy, &networks);
    if policy.lan {
        for net in not_private(&networks) {
            plain::note(&format!("{net} is not a private network and stays blocked"));
        }
    }
    if args.dry_run {
        let net =
            free_tunnel_net(&addresses, &routes).ok_or("no address for the tunnel is free")?;
        let resolver = net.hosts().nth(1).unwrap_or(net.addr());
        let tunnel = Tunnel {
            name: SAMPLE_NAME.into(),
            resolver,
        };
        print!("{}", describe(Os::CURRENT, &openings, &tunnel));
        return Ok(ExitCode::SUCCESS);
    }

    let home = env::var_os("HOME");
    let options = Options {
        server: Server {
            source: Source {
                version: env!("CARGO_PKG_VERSION").into(),
                given: args.server_binary.clone(),
                hx: hx.clone(),
                cache: hx_core::dirs::cache_dir(
                    env::var_os("XDG_CACHE_HOME").as_deref(),
                    home.as_deref().map(OsStr::new),
                ),
                tools: tool_dirs(),
            },
            destination,
            address: policy.server,
            hx,
            dns: args.dns.or(config.dns),
            dead_after: args
                .dead_after
                .or(config.dead_after)
                .unwrap_or(config::DEFAULT_DEAD_AFTER),
            newer_options: ssh.known,
            binary: None,
        },
        policy,
        exec: args.exec.clone(),
        interactive,
    };
    runtime.block_on(tunnel(options))
}

fn destination(args: &ShuttleArgs, config: &ShuttleConfig) -> Result<Destination, String> {
    match (&args.host, &config.host) {
        (Some(host), _) => Ok(host.clone()),
        (None, Some(host)) => host
            .parse()
            .map_err(|err| format!("host \"{host}\" in the config file: {err}")),
        (None, None) => {
            usage_error("pass the SSH server, or set host in the [shuttle] section of the config")
        }
    }
}

/// Runs the session, prints what happens, and turns its end into an exit
/// code.
async fn tunnel(options: Options) -> Result<ExitCode, String> {
    let start = Instant::now();
    let (events, mut queue) = mpsc::unbounded_channel();
    let (quit, quitting) = oneshot::channel();
    let interrupted = tokio::spawn(wait_for_signal(quit));
    let printer = tokio::spawn(async move {
        while let Some(event) = queue.recv().await {
            if let Some(line) = plain::line(&event) {
                plain::event(start.elapsed(), &line);
            }
        }
    });
    let result = session::run(options, events, quitting).await;
    // The session has dropped its end, so this prints the rest and ends.
    let _ = printer.await;
    let interrupted = interrupted.is_finished() && interrupted.await.unwrap_or(false);
    let quit_code = if interrupted {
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
        Err(_) if interrupted => return Ok(quit_code),
        Err(message) => return Err(message),
    };
    // A closed terminal is no reason to panic.
    let _ = io::stdout().write_all(plain::summary(&report).as_bytes());
    match report.ending {
        Ending::Quit => Ok(quit_code),
        Ending::Dead(reason) => Err(format!("the connection died: {reason}")),
        Ending::Broken(message) => Err(message),
    }
}

/// Asks the session to stop at the first signal. Returns whether it was
/// Ctrl-C. Later signals change nothing: the network is being restored.
async fn wait_for_signal(quit: oneshot::Sender<()>) -> bool {
    let signals = (
        signal(SignalKind::interrupt()),
        signal(SignalKind::terminate()),
        signal(SignalKind::hangup()),
    );
    let (Ok(mut interrupt), Ok(mut terminate), Ok(mut hangup)) = signals else {
        // Without handlers the signals end hx, and the root helper keeps to
        // its policy.
        std::future::pending::<()>().await;
        return false;
    };
    let interrupted = tokio::select! {
        _ = interrupt.recv() => true,
        _ = terminate.recv() => false,
        _ = hangup.recv() => false,
    };
    let _ = quit.send(());
    interrupted
}
