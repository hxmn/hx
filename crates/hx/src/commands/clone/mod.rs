//! `hx clone`: clone every repository of a GitHub or GitLab profile
//! (ADR-0017).

mod render;
mod report;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

use hx_clone::{CloneOptions, Profile, Protocol, Token, clone_all, list_repositories};

use super::canonicalize;
use crate::cli::CloneArgs;
use crate::ui::output::{Output, exit_code, print_json};
use crate::ui::text::{RenderContext, plural};
use report::{Report, Summary};

#[cfg(test)]
pub use report::DOCUMENTED_NAMES as REPORT_NAMES;

pub fn run(args: &CloneArgs) -> anyhow::Result<ExitCode> {
    let output = Output::new(args.json);
    let profile = &args.profile;
    let progress = output.start_spinner(format!(
        "Asking {} for the repositories of {}…",
        profile.host, profile.user
    ));
    let login = Token::from_login(profile);
    let has_login = login.is_some();
    let token = Token::from_variables(profile, &|name| std::env::var(name).ok()).or(login);
    let listed = list_repositories(profile, token.as_ref());
    progress.finish_and_clear();
    let listed = listed?;
    if output.human && token.is_none() {
        print_login_note(profile);
    }

    let message = |done: usize| {
        let all = plural(listed.len(), "repository", "repositories");
        format!("Cloning {all}, {done} done…")
    };
    let progress = output.start_spinner(message(0));
    let done = AtomicUsize::new(0);
    let options = CloneOptions {
        protocol: if args.ssh {
            Protocol::Ssh
        } else {
            Protocol::Https
        },
        login: has_login.then(|| (profile.host.clone(), profile.forge.login_program())),
    };
    let dir = args.dir.clone().unwrap_or_else(|| PathBuf::from("."));
    let repos = clone_all(&listed, &dir, &options, &|| {
        progress.set_message(message(done.fetch_add(1, Ordering::Relaxed) + 1));
    });
    progress.finish_and_clear();
    let repos = repos?;

    let summary = Summary::new(&repos);
    let code = exit_code(summary.failed);
    if args.json {
        print_json(&Report::new(profile, &repos, summary))?;
        return Ok(code);
    }
    let current_dir = std::env::current_dir().ok().and_then(canonicalize);
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .and_then(canonicalize);
    let cx = RenderContext {
        now: SystemTime::now(),
        current_dir: current_dir.as_deref(),
        home: home.as_deref(),
    };
    let table = render::table(&repos, &cx);
    for line in &table {
        println!("{line}");
    }
    if !table.is_empty() {
        println!();
    }
    println!("{}", render::summary_line(&summary));
    for error in render::error_lines(&repos, &cx) {
        eprintln!("{error}");
    }
    Ok(code)
}

fn print_login_note(profile: &Profile) {
    // Without HTTPS no login is used: docs/adrs/ADR-0017-clone-listing-and-safety.md
    if profile.is_https {
        let program = profile.forge.login_program();
        eprintln!(
            "note: only public repositories are listed; `{program} auth login --hostname {}` \
             gives access to private ones",
            profile.host
        );
    }
}
