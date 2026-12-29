//! What `ssh -G` says about a destination.

/// Why hx cannot work with the configuration of a host.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SshConfigError {
    /// The connection goes through another host or program.
    #[error(
        "the ssh configuration of this host has {0}: servers behind a jump host are not \
         supported yet"
    )]
    Proxy(&'static str),
    /// ssh did not say where the host is.
    #[error("ssh -G names no {0}")]
    Missing(&'static str),
}

/// The part of ssh's configuration that hx needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshConfig {
    /// Where ssh would connect to.
    pub hostname: String,
    /// The port of the SSH server.
    pub port: u16,
    /// Options that this ssh knows, among those that newer ones added.
    pub known_options: Vec<&'static str>,
}

/// Newer options, with the values the tunnel needs. An older ssh refuses
/// them, so they are passed only if `ssh -G` lists them.
pub const NEWER_OPTIONS: [&str; 2] = ["ForkAfterAuthentication=no", "StdinNull=no"];

/// Reads the output of `ssh -G`.
///
/// # Errors
///
/// Fails when the host is reached through another one, and when `text` names no
/// host or port.
pub fn parse(text: &str) -> Result<SshConfig, SshConfigError> {
    let value = |wanted: &str| {
        text.lines().find_map(|line| {
            let (key, value) = line.split_once(' ')?;
            key.eq_ignore_ascii_case(wanted).then_some(value.trim())
        })
    };
    for option in ["ProxyJump", "ProxyCommand"] {
        if value(option).is_some_and(|value| !value.eq_ignore_ascii_case("none")) {
            return Err(SshConfigError::Proxy(option));
        }
    }
    let known = NEWER_OPTIONS
        .into_iter()
        .filter(|option| value(option.split('=').next().unwrap_or(option)).is_some())
        .collect();
    Ok(SshConfig {
        hostname: value("hostname")
            .ok_or(SshConfigError::Missing("host"))?
            .to_string(),
        port: value("port")
            .and_then(|port| port.parse().ok())
            .ok_or(SshConfigError::Missing("port"))?,
        known_options: known,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_pinned_parts() {
        let config = parse("user me\nhostname 203.0.113.1\nport 2222\nstdinnull no\n").unwrap();
        assert_eq!(config.hostname, "203.0.113.1");
        assert_eq!(config.port, 2222);
        assert_eq!(config.known_options, ["StdinNull=no"]);
        assert!(parse("port 22\n").is_err());
    }

    #[test]
    fn jump_hosts_are_refused() {
        let with = |line: &str| parse(&format!("hostname vps\nport 22\n{line}\n"));
        let error = with("proxyjump bastion").unwrap_err();
        assert_eq!(error, SshConfigError::Proxy("ProxyJump"));
        assert!(with("proxycommand nc %h %p").is_err());
        assert!(with("proxycommand none").is_ok());
        assert!(with("proxyusefdpass no").is_ok());
    }
}
