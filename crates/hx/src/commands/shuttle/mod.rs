//! `hx shuttle`: checks what can be checked, then runs the session.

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

use anyhow::Context;
use hx_shuttle::fast_path::FastPathPort;
use hx_shuttle::fetch::{BinarySource, tool_dirs};
use hx_shuttle::link::LinkSettings;
use hx_shuttle::preflight::{self, PreflightError, PreviousRun};
use hx_shuttle::session::SessionOptions;
use hx_shuttle::ssh::Destination;
use hx_shuttle::{ShuttleConfig, config, root_helper};
use hx_shuttle_root::device::SAMPLE_NAME;
use hx_shuttle_root::journal::Journal;
use hx_shuttle_root::lock::{Os, TunDevice, describe};
use hx_shuttle_root::network::{connected_networks, free_tunnel_network, read_network};
use hx_shuttle_root::policy::{Openings, Policy, networks_kept_closed};
use hx_shuttle_root::system::RealSystem;
use ipnet::Ipv4Net;
use tokio::runtime::Runtime;

use crate::cli::{ShuttleArgs, TransportArg, usage_error};
use crate::config::Config;
use crate::ui::mode::is_interactive;

const PREVIOUS_RUN_UNREADABLE: &str = "cannot read what an earlier run left";

pub fn run(args: &ShuttleArgs, config: &Config) -> anyhow::Result<ExitCode> {
    if preflight::is_under_sudo() {
        usage_error("run hx shuttle without sudo: it asks for sudo when it needs it");
    }
    let hx = env::current_exe().context("cannot find the hx program")?;
    let runtime = Runtime::new().context("cannot start the async runtime")?;
    let interactive = is_interactive();
    if args.unlock {
        return unlock(&runtime, &hx, interactive);
    }
    start_session(args, &config.shuttle, &runtime, hx, interactive)
}

fn unlock(runtime: &Runtime, hx: &Path, interactive: bool) -> anyhow::Result<ExitCode> {
    let previous = preflight::read_previous_run(&Journal::default(), "");
    match previous.context(PREVIOUS_RUN_UNREADABLE)? {
        PreviousRun::Nothing => println!("Nothing to unlock."),
        PreviousRun::Running => anyhow::bail!("hx shuttle is running: quit it instead"),
        PreviousRun::Resume(_) | PreviousRun::Other(_) => {
            require_sudo(runtime, interactive);
            runtime.block_on(root_helper::unlock(hx, interactive))?;
            println!("Unlocked: the network is as before.");
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn require_sudo(runtime: &Runtime, interactive: bool) {
    if !interactive && !runtime.block_on(root_helper::is_sudo_free()) {
        usage_error("sudo would ask for a password: run hx shuttle in a terminal");
    }
}

fn start_session(
    args: &ShuttleArgs,
    config: &ShuttleConfig,
    runtime: &Runtime,
    hx: PathBuf,
    interactive: bool,
) -> anyhow::Result<ExitCode> {
    let destination = destination(args, config)?;
    let mut policy = Policy {
        server: SocketAddrV4::new([0, 0, 0, 0].into(), 0),
        lan: args.lan || config.lan,
        exclude: [&args.exclude[..], &config.exclude].concat(),
        restore: args.restore,
    };
    let (addresses, routes) = read_network(&mut RealSystem)?;
    let networks = connected_networks(&addresses);

    let mut pinned = None;
    if !args.dry_run {
        check_ssh_session(&policy, &networks, &destination);
        pinned = read_pinned_server(&destination)?;
        require_sudo(runtime, interactive);
    }

    let ssh = match preflight::read_ssh_config(&destination) {
        Err(PreflightError::Config(err)) => usage_error(&err.to_string()),
        result => result?,
    };
    policy.server = match pinned {
        // Only the pinned address answers under the old lock: docs/adrs/ADR-0009-shuttle-tunnel-and-lock.md
        Some(server) => server,
        None => {
            let server = preflight::resolve_server(&ssh)?;
            preflight::check_route(&mut RealSystem, *server.ip())?;
            server
        }
    };
    policy
        .check()
        .unwrap_or_else(|err| usage_error(&err.to_string()));
    let openings = Openings::new(&policy, &networks);
    if policy.lan {
        for net in networks_kept_closed(&networks) {
            plain::print_note(&format!("{net} is not a private network and stays blocked"));
        }
    }
    if args.dry_run {
        let tunnel = free_tunnel_network(&addresses, &routes)
            .context("no address for the tunnel is free")?;
        print_changes(args, &openings, tunnel);
        return Ok(ExitCode::SUCCESS);
    }

    let home = env::var_os("HOME");
    let tui = interactive && !args.no_tui;
    let options = SessionOptions {
        server: LinkSettings {
            source: BinarySource {
                version: env!("CARGO_PKG_VERSION").into(),
                given: args.server_binary.clone(),
                hx: hx.clone(),
                cache_dir: hx_core::dirs::cache_dir(
                    env::var_os("XDG_CACHE_HOME").as_deref(),
                    home.as_deref().map(OsStr::new),
                ),
                tool_dirs: tool_dirs(),
            },
            destination,
            address: policy.server,
            hx,
            dns: args.dns.or(config.dns),
            dead_after: args
                .dead_after
                .or(config.dead_after)
                .unwrap_or(config::DEFAULT_DEAD_AFTER),
            newer_options: ssh.known_options,
            binary: None,
        },
        policy,
        exec: args.exec.clone(),
        exec_output: !tui,
        fast_path: match (args.transport, args.udp_port) {
            (TransportArg::Ssh, _) => FastPathPort::Off,
            (TransportArg::Auto, None) => FastPathPort::AnyPort,
            (TransportArg::Auto, Some(port)) => FastPathPort::Port(port),
        },
        interactive,
        counters: Arc::default(),
    };
    runtime.block_on(live::run_tunnel(options, tui))
}

fn check_ssh_session(policy: &Policy, networks: &[Ipv4Net], destination: &Destination) {
    let session = env::var("SSH_CONNECTION").ok();
    if let Err(cut) = preflight::check_ssh_session(session.as_deref(), policy, networks) {
        let args: Vec<String> = env::args_os()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        usage_error(&refusal::refusal_text(&cut, &args, destination));
    }
}

fn read_pinned_server(destination: &Destination) -> anyhow::Result<Option<SocketAddrV4>> {
    let previous = preflight::read_previous_run(&Journal::default(), &destination.to_string());
    match previous.context(PREVIOUS_RUN_UNREADABLE)? {
        PreviousRun::Nothing => Ok(None),
        PreviousRun::Resume(server) => Ok(Some(server)),
        PreviousRun::Other(host) => usage_error(&format!(
            "a crashed run left this machine locked for {host}: run hx shuttle --unlock first"
        )),
        PreviousRun::Running => anyhow::bail!("hx shuttle is already running"),
    }
}

fn print_changes(args: &ShuttleArgs, openings: &Openings, tunnel: Ipv4Net) {
    let device = TunDevice {
        name: SAMPLE_NAME.into(),
        resolver: tunnel.hosts().nth(1).unwrap_or(tunnel.addr()),
    };
    print!("{}", describe(Os::CURRENT, openings, &device));
    if args.transport == TransportArg::Auto {
        let port = args
            .udp_port
            .map_or("one port".into(), |port| format!("port {port}"));
        let server = openings.server.ip();
        println!("\n# Later, if QUIC is available: UDP to {server}, {port}");
    }
}

fn destination(args: &ShuttleArgs, config: &ShuttleConfig) -> anyhow::Result<Destination> {
    match (&args.host, &config.host) {
        (Some(host), _) => Ok(host.clone()),
        (None, Some(host)) => host
            .parse()
            .with_context(|| format!("host \"{host}\" in the config file")),
        (None, None) => {
            usage_error("pass the SSH server, or set host in the [shuttle] section of the config")
        }
    }
}
