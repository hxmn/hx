//! `hx shuttle`: checks what can be checked, then runs the session of plan
//! US-04.

pub mod hidden;
mod live;
mod plain;
mod refusal;
mod tui;

use std::env;
use std::ffi::OsStr;
use std::net::SocketAddrV4;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use hx_shuttle::fast::Fast;
use hx_shuttle::fetch::{Source, tool_dirs};
use hx_shuttle::link::Server;
use hx_shuttle::preflight::{self, Previous};
use hx_shuttle::session::Options;
use hx_shuttle::ssh::Destination;
use hx_shuttle::{ShuttleConfig, config, root};
use hx_shuttle_root::device::SAMPLE_NAME;
use hx_shuttle_root::journal::Journal;
use hx_shuttle_root::lock::{Os, TunDevice, describe};
use hx_shuttle_root::network::{connected_networks, free_tunnel_network, read_network};
use hx_shuttle_root::policy::{Openings, Policy, networks_kept_closed};
use hx_shuttle_root::system::RealSystem;
use tokio::runtime::Runtime;

use crate::cli::{ShuttleArgs, TransportArg, usage_error};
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
    let (addresses, routes) = read_network(&mut RealSystem)?;
    let networks = connected_networks(&addresses);

    let mut pinned = None;
    if !args.dry_run {
        let session = env::var("SSH_CONNECTION").ok();
        preflight::check_ssh_session(session.as_deref(), &policy, &networks).unwrap_or_else(
            |cut| {
                let args: Vec<String> = env::args_os()
                    .skip(1)
                    .map(|arg| arg.to_string_lossy().into_owned())
                    .collect();
                usage_error(&refusal::message(&cut, &args, &destination))
            },
        );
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
        for net in networks_kept_closed(&networks) {
            plain::note(&format!("{net} is not a private network and stays blocked"));
        }
    }
    if args.dry_run {
        let net =
            free_tunnel_network(&addresses, &routes).ok_or("no address for the tunnel is free")?;
        let resolver = net.hosts().nth(1).unwrap_or(net.addr());
        let tunnel = TunDevice {
            name: SAMPLE_NAME.into(),
            resolver,
        };
        print!("{}", describe(Os::CURRENT, &openings, &tunnel));
        if args.transport == TransportArg::Auto {
            let port = args
                .udp_port
                .map_or("one port".into(), |port| format!("port {port}"));
            let server = openings.server.ip();
            println!("\n# Later, if QUIC is available: UDP to {server}, {port}");
        }
        return Ok(ExitCode::SUCCESS);
    }

    let home = env::var_os("HOME");
    let tui = interactive && !args.no_tui;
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
        // It would be written over the screen.
        exec_output: !tui,
        fast: match (args.transport, args.udp_port) {
            (TransportArg::Ssh, _) => Fast::Off,
            (TransportArg::Auto, None) => Fast::AnyPort,
            (TransportArg::Auto, Some(port)) => Fast::Port(port),
        },
        interactive,
        counters: Arc::default(),
    };
    runtime.block_on(live::tunnel(options, tui))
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
