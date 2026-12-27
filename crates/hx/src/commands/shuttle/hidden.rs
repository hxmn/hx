//! The subcommands that `hx shuttle` runs of itself. They are not for
//! people, so clap does not know them.

use std::ffi::OsString;
use std::net::SocketAddrV4;

use hx_shuttle::ssh::bootstrap::SERVER_SUBCOMMAND;
use hx_shuttle::ssh::command::DIAL_SUBCOMMAND;
use hx_shuttle_root::helper;

/// Runs a hidden subcommand. `None` when `args` name none.
pub fn dispatch(args: impl Iterator<Item = OsString>) -> Option<anyhow::Result<()>> {
    let args: Vec<OsString> = args.collect();
    let (name, args) = args.split_first()?;
    let result = match name.to_str()? {
        helper::SUBCOMMAND => helper::run(args),
        SERVER_SUBCOMMAND => run_server(args),
        DIAL_SUBCOMMAND => run_dial(args),
        _ => return None,
    };
    Some(result.map_err(anyhow::Error::msg))
}

fn run_server(args: &[OsString]) -> Result<(), String> {
    let dns = match args {
        [] => None,
        [dns] => Some(parse_argument(dns)?),
        _ => return Err(not_for_people()),
    };
    hx_shuttle::hidden::run_server(dns)
}

fn run_dial(args: &[OsString]) -> Result<(), String> {
    let [ip, port, tun] = args else {
        return Err(not_for_people());
    };
    let server = SocketAddrV4::new(parse_argument(ip)?, parse_argument(port)?);
    hx_shuttle::hidden::run_dial(server, &tun.to_string_lossy())
}

fn parse_argument<T: std::str::FromStr>(text: &OsString) -> Result<T, String> {
    let parsed = text.to_str().and_then(|text| text.parse().ok());
    parsed.ok_or_else(not_for_people)
}

fn not_for_people() -> String {
    "this subcommand is started by hx shuttle".into()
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
