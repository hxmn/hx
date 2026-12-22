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
    // What hx shuttle runs of itself, as root and on the server. It reads no
    // config and no environment, and clap would show it in completions.
    let result = match commands::shuttle::hidden::dispatch(std::env::args_os().skip(1)) {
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
            Some(Command::Shuttle(_)) => Topic::Shuttle,
            Some(Command::Completion(_)) | None => Topic::Overview,
        };
        print!("{}", meta::agents_help::render(topic));
        return Ok(ExitCode::SUCCESS);
    }
    if cli.changelog {
        let version = env!("CARGO_PKG_VERSION");
        let entry = meta::changelog::current(meta::changelog::CHANGELOG, version)
            .ok_or_else(|| anyhow::anyhow!("the changelog has no entry for this version"))?;
        println!("{entry}");
        return Ok(ExitCode::SUCCESS);
    }
    if cli.full_changelog {
        print!("{}", meta::changelog::CHANGELOG);
        return Ok(ExitCode::SUCCESS);
    }
    let Some(command) = cli.command else {
        // Flags were given but no command: show help on stderr and exit 2,
        // the same as clap does for no arguments at all.
        eprint!("{}", Cli::command().render_help());
        return Ok(ExitCode::from(2));
    };
    // Needs no config: a broken config file must not break shell startup.
    if let Command::Completion(args) = &command {
        clap_complete::generate(
            args.shell,
            &mut Cli::command(),
            "hx",
            &mut std::io::stdout(),
        );
        return Ok(ExitCode::SUCCESS);
    }
    let config = config::load(cli.config.as_deref())?;
    match command {
        Command::Clean(args) => commands::clean::run(&args, &config),
        Command::MacClean(args) => commands::mac_clean::run(&args, &config),
        Command::Dedup(args) => commands::dedup::run(&args),
        Command::Pull(args) => commands::pull::run(&args),
        Command::Shuttle(args) => commands::shuttle::run(&args, &config),
        Command::Completion(_) => unreachable!("handled before the config is loaded"),
    }
}
