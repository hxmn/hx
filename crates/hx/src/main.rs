//! The `hx` command line program.

mod cli;
mod commands;
mod config;
mod meta;
mod ui;

use std::process::ExitCode;

use clap::{CommandFactory, Parser};

use cli::{Cli, Command};
use meta::agents_help::Topic;

fn main() -> ExitCode {
    // Hidden subcommands never reach clap: docs/adrs/ADR-0009-shuttle-tunnel-and-lock.md
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let hidden = commands::shuttle::hidden::dispatch(args.iter().cloned())
        .or_else(|| commands::disk_info::root::dispatch(&args));
    let result = match hidden {
        Some(result) => result.map(|()| ExitCode::SUCCESS),
        None => run(Cli::parse()),
    };
    match result {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::from(1)
        }
    }
}

fn run(cli: Cli) -> anyhow::Result<ExitCode> {
    if cli.agents_help {
        let topic = match cli.command {
            Some(Command::Clean(_)) => Topic::Clean,
            Some(Command::MacClean(_)) => Topic::MacClean,
            Some(Command::Dedup(_)) => Topic::Dedup,
            Some(Command::Pull(_)) => Topic::Pull,
            Some(Command::Clone(_)) => Topic::Clone,
            Some(Command::DiskInfo(_)) => Topic::DiskInfo,
            Some(Command::Shuttle(_)) => Topic::Shuttle,
            Some(Command::Completion(_)) | None => Topic::Overview,
        };
        print!("{}", meta::agents_help::reference_text(topic));
        return Ok(ExitCode::SUCCESS);
    }
    if cli.changelog {
        let version = env!("CARGO_PKG_VERSION");
        let entry = meta::changelog::current_section(meta::changelog::CHANGELOG, version)
            .ok_or_else(|| anyhow::anyhow!("the changelog has no entry for this version"))?;
        println!("{entry}");
        return Ok(ExitCode::SUCCESS);
    }
    if cli.full_changelog {
        print!("{}", meta::changelog::CHANGELOG);
        return Ok(ExitCode::SUCCESS);
    }
    let Some(command) = cli.command else {
        eprint!("{}", Cli::command().render_help());
        return Ok(ExitCode::from(2));
    };
    let config = || config::load(cli.config.as_deref());
    match command {
        Command::Clean(args) => commands::clean::run(&args, &config()?),
        Command::MacClean(args) => commands::mac_clean::run(&args, &config()?),
        Command::Dedup(args) => {
            config()?;
            commands::dedup::run(&args)
        }
        Command::Pull(args) => {
            config()?;
            commands::pull::run(&args)
        }
        Command::Clone(args) => {
            config()?;
            commands::clone::run(&args)
        }
        Command::DiskInfo(args) => {
            config()?;
            commands::disk_info::run(&args)
        }
        Command::Shuttle(args) => commands::shuttle::run(&args, &config()?),
        // A broken config must not break the start of a shell: docs/adrs/ADR-0003-agent-help.md
        Command::Completion(args) => {
            clap_complete::generate(
                args.shell,
                &mut Cli::command(),
                "hx",
                &mut std::io::stdout(),
            );
            Ok(ExitCode::SUCCESS)
        }
    }
}
