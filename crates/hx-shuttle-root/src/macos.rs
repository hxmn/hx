//! Applies the lock on macOS: pf, route and scutil.

use std::net::Ipv4Addr;

use crate::journal::Change;
use crate::pf;
use crate::policy::Openings;
use crate::system::System;

const MAIN_RULES: &str = "/etc/pf.conf";
const DNS_KEY: &str = "State:/Network/Service/hx-shuttle/DNS";

/// Loads the anchor, makes sure that pf runs and reaches it, and forgets the
/// states: an old state would let its connection skip the rules. Returns the
/// token when pf had to be enabled, or `enable` asks for one.
pub fn load_filter(
    system: &mut dyn System,
    openings: &Openings,
    tun: &str,
    enable: bool,
) -> Result<Option<String>, String> {
    if !reaches_anchor(system)? {
        let stock = system.read(MAIN_RULES).unwrap_or_default();
        if !stock.contains(pf::PARENT_ANCHOR) {
            return Err(format!(
                "the main rules of pf do not evaluate com.apple/*, and neither does {MAIN_RULES}"
            ));
        }
        system.run("pfctl", &["-f", MAIN_RULES], "")?;
        if !reaches_anchor(system)? {
            return Err("the main rules of pf do not evaluate com.apple/*".into());
        }
    }
    let rules = pf::rules(openings, tun);
    system.run("pfctl", &["-a", pf::ANCHOR, "-f", "-"], &rules)?;
    let mut token = None;
    if enable || !is_enabled(system)? {
        let output = system.run("pfctl", &["-E"], "")?;
        token = Some(parse_token(&output.stderr).or_else(|| parse_token(&output.stdout))).flatten();
        if token.is_none() {
            return Err("pfctl -E did not print a token".into());
        }
    }
    system.run("pfctl", &["-F", "states"], "")?;
    Ok(token)
}

fn reaches_anchor(system: &mut dyn System) -> Result<bool, String> {
    let output = system.run("pfctl", &["-s", "rules"], "")?;
    Ok(output.stdout.contains(pf::PARENT_ANCHOR))
}

fn is_enabled(system: &mut dyn System) -> Result<bool, String> {
    let output = system.run("pfctl", &["-s", "info"], "")?;
    Ok(output.stdout.contains("Status: Enabled"))
}

/// `Token : 1234567890`
fn parse_token(text: &str) -> Option<String> {
    let token = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("Token : "))?;
    let token = token.trim();
    (!token.is_empty() && token.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| token.to_string())
}

/// The filter as the kernel holds it, with everything the lock depends on.
pub fn filter_text(system: &mut dyn System) -> Result<String, String> {
    if !is_enabled(system)? {
        return Err("pf was disabled".into());
    }
    if !reaches_anchor(system)? {
        return Err("the main rules of pf were replaced".into());
    }
    let mut text = system
        .run("pfctl", &["-a", pf::ANCHOR, "-s", "rules"], "")?
        .stdout;
    for table in ["hx_server", "hx_local", "hx_bcast", "hx_dhcp"] {
        let args = ["-a", pf::ANCHOR, "-t", table, "-T", "show"];
        text += &format!("{table}:\n{}", system.run("pfctl", &args, "")?.stdout);
    }
    Ok(text)
}

/// The commands that lead all traffic into the tunnel. The routes are more
/// specific than the default route, which stays as it is.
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

/// What scutil is told, so that every lookup goes to the tunnel. The entry
/// lives in memory and is gone after a reboot.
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

pub fn undo(system: &mut dyn System, change: &Change) -> Result<(), String> {
    match change {
        Change::Filter => system
            .run("pfctl", &["-a", pf::ANCHOR, "-F", "all"], "")
            .map(|_| ()),
        Change::PfToken(token) => system.run("pfctl", &["-X", token], "").map(|_| ()),
        Change::Tunnel(tun) => {
            // They go with the device; it is no problem when they are gone.
            for command in routes(tun, "delete") {
                let words: Vec<&str> = command.split(' ').collect();
                let _ = system.run(words[0], &words[1..], "");
            }
            Ok(())
        }
        Change::Dns => {
            let script = format!("remove {DNS_KEY}\nquit\n");
            system.run("scutil", &[], &script).map(|_| ())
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
