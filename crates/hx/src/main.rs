mod cli;
mod meta;

use std::process::ExitCode;

use clap::{CommandFactory, Parser};

use cli::Cli;

fn main() -> ExitCode {
    let cli = Cli::parse();
    if cli.changelog {
        let version = env!("CARGO_PKG_VERSION");
        return match meta::changelog::current(meta::changelog::CHANGELOG, version) {
            Some(entry) => {
                println!("{entry}");
                ExitCode::SUCCESS
            }
            None => {
                eprintln!("error: the changelog has no entry for this version");
                ExitCode::from(1)
            }
        };
    }
    if cli.full_changelog {
        print!("{}", meta::changelog::CHANGELOG);
        return ExitCode::SUCCESS;
    }
    // Flags were given but no command: show help on stderr and exit 2, the
    // same as clap does for no arguments at all.
    eprint!("{}", Cli::command().render_help());
    ExitCode::from(2)
}
