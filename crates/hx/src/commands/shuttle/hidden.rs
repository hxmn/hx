//! The subcommands that `hx shuttle` runs of itself. They are not for
//! people, so clap does not know them.

use std::ffi::OsString;
use std::net::SocketAddrV4;

use anyhow::Context;
use hx_shuttle::ssh::bootstrap::SERVER_SUBCOMMAND;
use hx_shuttle::ssh::command::DIAL_SUBCOMMAND;
use hx_shuttle_root::helper;

const NOT_FOR_PEOPLE: &str = "this subcommand is started by hx shuttle";

/// Runs a hidden subcommand. `None` when `args` name none.
pub fn dispatch(args: impl Iterator<Item = OsString>) -> Option<anyhow::Result<()>> {
    let args: Vec<OsString> = args.collect();
    let (name, args) = args.split_first()?;
    let result = match name.to_str()? {
        helper::SUBCOMMAND => helper::run(args).map_err(Into::into),
        SERVER_SUBCOMMAND => run_server(args),
        DIAL_SUBCOMMAND => run_dial(args),
        _ => return None,
    };
    Some(result)
}

fn run_server(args: &[OsString]) -> anyhow::Result<()> {
    let dns = match args {
        [] => None,
        [dns] => Some(parse_argument(dns)?),
        _ => anyhow::bail!(NOT_FOR_PEOPLE),
    };
    Ok(hx_shuttle::hidden::run_server(dns)?)
}

fn run_dial(args: &[OsString]) -> anyhow::Result<()> {
    let [ip, port, tun] = args else {
        anyhow::bail!(NOT_FOR_PEOPLE);
    };
    let server = SocketAddrV4::new(parse_argument(ip)?, parse_argument(port)?);
    Ok(hx_shuttle::hidden::run_dial(
        server,
        &tun.to_string_lossy(),
    )?)
}

fn parse_argument<T: std::str::FromStr>(text: &OsString) -> anyhow::Result<T> {
    let parsed = text.to_str().and_then(|text| text.parse().ok());
    parsed.context(NOT_FOR_PEOPLE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Option<anyhow::Result<()>> {
        dispatch(args.iter().map(OsString::from))
    }

    #[test]
    fn only_hidden_names_are_taken() {
        assert!(run(&[]).is_none());
        assert!(run(&["shuttle", "vps"]).is_none());
        assert!(run(&["--version"]).is_none());
        for args in [
            &["__shuttle-dial", "vps", "22", "-"][..],
            &["__shuttle-dial"],
            &["__shuttle-server", "one.one.one.one"],
        ] {
            assert!(run(args).unwrap().is_err(), "{args:?}");
        }
    }
}
