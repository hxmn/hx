//! Applies the lock on macOS: pf, route and scutil.

use std::net::Ipv4Addr;

use crate::journal::Change;
use crate::pf;
use crate::policy::Openings;
use crate::system::{System, ToolError, run_line};

const MAIN_RULES_FILE: &str = "/etc/pf.conf";
const DNS_KEY: &str = "State:/Network/Service/hx-shuttle/DNS";

/// Why the filter does not work on macOS.
#[derive(Debug, thiserror::Error)]
pub enum MacosError {
    /// A tool is missing or failed.
    #[error(transparent)]
    Tool(#[from] ToolError),
    /// Neither the loaded main rules nor those on disk would evaluate the
    /// rules of the lock.
    #[error("the main rules of pf do not evaluate com.apple/*, and neither does {MAIN_RULES_FILE}")]
    ForeignRules,
    /// Loading the main rules again did not help.
    #[error("the main rules of pf do not evaluate com.apple/*")]
    AnchorUnreached,
    /// pf was enabled, and nothing could release it again.
    #[error("pfctl -E did not print a token")]
    NoToken,
    /// Something turned pf off while the lock was on.
    #[error("pf was disabled")]
    Disabled,
    /// Something loaded other main rules while the lock was on.
    #[error("the main rules of pf were replaced")]
    RulesReplaced,
}

/// Loads the filter and makes sure that pf runs and evaluates it. Returns a
/// token when pf had to be enabled, or `enable` asks for one.
///
/// # Errors
///
/// Fails when a tool does, when pf would not evaluate the rules, and when it
/// gives no token.
pub fn load_filter(
    system: &mut dyn System,
    openings: &Openings,
    tun: &str,
    enable: bool,
) -> Result<Option<String>, MacosError> {
    if !reaches_anchor(system)? {
        let stock = system.read(MAIN_RULES_FILE).unwrap_or_default();
        if !stock.contains(pf::PARENT_ANCHOR) {
            return Err(MacosError::ForeignRules);
        }
        system.run("pfctl", &["-f", MAIN_RULES_FILE], "")?;
        if !reaches_anchor(system)? {
            return Err(MacosError::AnchorUnreached);
        }
    }
    let rules = pf::rules(openings, tun);
    system.run("pfctl", &["-a", pf::ANCHOR, "-f", "-"], &rules)?;
    let mut token = None;
    if enable || !is_enabled(system)? {
        let output = system.run("pfctl", &["-E"], "")?;
        token = Some(parse_token(&output.stderr).or_else(|| parse_token(&output.stdout))).flatten();
        if token.is_none() {
            return Err(MacosError::NoToken);
        }
    }
    system.run("pfctl", &["-F", "states"], "")?;
    Ok(token)
}

fn reaches_anchor(system: &mut dyn System) -> Result<bool, ToolError> {
    let output = system.run("pfctl", &["-s", "rules"], "")?;
    Ok(output.stdout.contains(pf::PARENT_ANCHOR))
}

fn is_enabled(system: &mut dyn System) -> Result<bool, ToolError> {
    let output = system.run("pfctl", &["-s", "info"], "")?;
    Ok(output.stdout.contains("Status: Enabled"))
}

fn parse_token(text: &str) -> Option<String> {
    let token = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("Token : "))?;
    let token = token.trim();
    (!token.is_empty() && token.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| token.to_string())
}

/// The filter as the kernel holds it, with everything the lock depends on.
///
/// # Errors
///
/// Fails when a tool does, and when pf is off or no longer evaluates the rules.
pub fn read_filter(system: &mut dyn System) -> Result<String, MacosError> {
    if !is_enabled(system)? {
        return Err(MacosError::Disabled);
    }
    if !reaches_anchor(system)? {
        return Err(MacosError::RulesReplaced);
    }
    let mut text = system
        .run("pfctl", &["-a", pf::ANCHOR, "-s", "rules"], "")?
        .stdout;
    for table in ["hx_server", "hx_local", "hx_bcast", "hx_dhcp"] {
        let args = ["-a", pf::ANCHOR, "-t", table, "-T", "show"];
        text += table;
        text += ":\n";
        text += &system.run("pfctl", &args, "")?.stdout;
    }
    Ok(text)
}

/// The commands that lead all traffic into the tunnel.
#[must_use]
pub fn route_commands(tun: &str) -> Vec<String> {
    routes(tun, "add")
}

fn routes(tun: &str, action: &str) -> Vec<String> {
    [
        ("-inet", "0.0.0.0/1"),
        ("-inet", "128.0.0.0/1"),
        ("-inet6", "::/1"),
        ("-inet6", "8000::/1"),
    ]
    .map(|(family, net)| format!("route -n {action} {family} -net {net} -interface {tun}"))
    .to_vec()
}

/// The input for scutil that sends every lookup to the tunnel.
#[must_use]
pub fn dns_script(resolver: Ipv4Addr) -> String {
    format!(
        "\
d.init
d.add ServerAddresses * {resolver}
d.add SupplementalMatchDomains * \"\"
d.add SupplementalMatchOrder # 1
set {DNS_KEY}
quit
"
    )
}

/// Undoes one change. What is gone already is no error.
///
/// # Errors
///
/// Fails when pfctl or scutil does.
pub fn undo(system: &mut dyn System, change: &Change) -> Result<(), ToolError> {
    match change {
        Change::Filter => system
            .run("pfctl", &["-a", pf::ANCHOR, "-F", "all"], "")
            .map(drop),
        Change::PfToken(token) => system.run("pfctl", &["-X", token], "").map(drop),
        Change::Tunnel(tun) => {
            // The routes may have disappeared with the device: docs/specs/SPEC-0004-macos.md
            for command in routes(tun, "delete") {
                let _ = run_line(system, &command);
            }
            Ok(())
        }
        Change::Dns => {
            let script = format!("remove {DNS_KEY}\nquit\n");
            system.run("scutil", &[], &script).map(drop)
        }
        Change::RpFilter { .. } => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_is_a_number() {
        let output = "No ALTQ support in kernel\npf enabled\nToken : 17291834719283\n";
        assert_eq!(parse_token(output).as_deref(), Some("17291834719283"));
        assert_eq!(parse_token("pf enabled\n"), None);
        assert_eq!(parse_token("Token : -a x\n"), None);
    }
}
