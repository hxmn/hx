//! What `ssh -G` says about a destination.

/// The part of ssh's configuration that hx needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshConfig {
    pub hostname: String,
    pub port: u16,
    /// Options that this ssh knows, among those that newer ones added.
    pub known_options: Vec<&'static str>,
}

/// Newer options, with the values the tunnel needs. An older ssh refuses
/// them, so they are passed only if `ssh -G` lists them.
pub const NEWER_OPTIONS: [&str; 2] = ["ForkAfterAuthentication=no", "StdinNull=no"];

/// Reads the output of `ssh -G`. The error is for people.
pub fn parse(text: &str) -> Result<SshConfig, String> {
    let value = |wanted: &str| {
        text.lines().find_map(|line| {
            let (key, value) = line.split_once(' ')?;
            key.eq_ignore_ascii_case(wanted).then_some(value.trim())
        })
    };
    for option in ["ProxyJump", "ProxyCommand"] {
        if value(option).is_some_and(|value| !value.eq_ignore_ascii_case("none")) {
            return Err(format!(
                "the ssh configuration of this host has {option}: servers behind a jump host \
                 are not supported yet"
            ));
        }
    }
    let known = NEWER_OPTIONS
        .into_iter()
        .filter(|option| value(option.split('=').next().unwrap_or(option)).is_some())
        .collect();
    Ok(SshConfig {
        hostname: value("hostname").ok_or("ssh -G names no host")?.to_string(),
        port: value("port")
            .and_then(|port| port.parse().ok())
            .ok_or("ssh -G names no port")?,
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
        assert!(with("proxyjump bastion").unwrap_err().contains("ProxyJump"));
        assert!(with("proxycommand nc %h %p").is_err());
        assert!(with("proxycommand none").is_ok());
        assert!(with("proxyusefdpass no").is_ok());
    }
}
