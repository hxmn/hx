//! Tokens from the environment and from `gh` and `glab` (ADR-0017).

use std::io::{self, Write};
use std::process::{Command, Stdio};

use crate::profile::{Forge, Profile};

// A login is asked for without them, or they would hide it: docs/specs/SPEC-0009-forges.md
const TOKEN_VARS: &[&str] = &[
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GITLAB_TOKEN",
    "GITLAB_ACCESS_TOKEN",
    "OAUTH_TOKEN",
];

/// Where a token is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenSource {
    /// An environment variable of this name.
    Variable(&'static str),
    /// The login of this program: `gh` or `glab`.
    Login(&'static str),
}

/// A secret that shows the forge who is asking.
pub struct Token {
    /// Where it is from.
    pub source: TokenSource,
    pub(crate) secret: String,
}

impl Token {
    /// The token in the environment that may be sent to the forge of
    /// `profile`, if there is one. `read_variable` returns the value of an
    /// environment variable.
    pub fn from_variables(
        profile: &Profile,
        read_variable: &dyn Fn(&str) -> Option<String>,
    ) -> Option<Self> {
        let read = |name: &str| {
            let value = read_variable(name)?.trim().to_string();
            (!value.is_empty()).then_some(value)
        };
        let variables: &[&'static str] = match profile.forge {
            Forge::GitHub => &["GH_TOKEN", "GITHUB_TOKEN"],
            Forge::GitLab => {
                let trusted = read("GITLAB_HOST").unwrap_or_else(|| "gitlab.com".to_string());
                let trusted = trusted.trim_start_matches("https://").trim_end_matches('/');
                // A foreign server would collect it: docs/adrs/ADR-0017-clone-listing-and-safety.md
                if !profile.is_https || !profile.host.eq_ignore_ascii_case(trusted) {
                    return None;
                }
                &["GITLAB_TOKEN"]
            }
        };
        variables.iter().find_map(|&variable| {
            let secret = read(variable)?;
            let source = TokenSource::Variable(variable);
            Some(Self { source, secret })
        })
    }

    /// The token of the user's login in `gh` or `glab` at the host of
    /// `profile`. `None` when the program is not installed or has no login
    /// there.
    #[must_use]
    pub fn from_login(profile: &Profile) -> Option<Self> {
        if !profile.is_https {
            return None;
        }
        let program = profile.forge.login_program();
        let mut command = Command::new(program);
        command.args(["auth", "git-credential", "get"]);
        for name in TOKEN_VARS {
            command.env_remove(name);
        }
        let secret = ask_helper(&mut command, &profile.host).ok()??;
        let source = TokenSource::Login(program);
        Some(Self { source, secret })
    }
}

fn ask_helper(command: &mut Command, host: &str) -> io::Result<Option<String>> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        write!(stdin, "protocol=https\nhost={host}\n\n")?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let password = text.lines().find_map(|line| line.strip_prefix("password="));
    Ok(password
        .filter(|secret| !secret.is_empty())
        .map(str::to_string))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(link: &str, variables: &[(&str, &str)]) -> Option<(TokenSource, String)> {
        let read = |name: &str| {
            let found = variables.iter().find(|(variable, _)| *variable == name)?;
            Some(found.1.to_string())
        };
        let token = Token::from_variables(&link.parse().unwrap(), &read)?;
        Some((token.source, token.secret))
    }

    fn secret_from(variable: &'static str) -> (TokenSource, String) {
        (TokenSource::Variable(variable), "secret".to_string())
    }

    #[test]
    fn github_tokens_go_only_to_github() {
        let variables = [("GH_TOKEN", " "), ("GITHUB_TOKEN", "secret\n")];
        assert_eq!(
            token("https://github.com/u", &variables),
            Some(secret_from("GITHUB_TOKEN"))
        );
        assert_eq!(token("https://gitlab.com/u", &variables), None);
    }

    #[test]
    fn a_gitlab_token_goes_only_to_its_host() {
        let secret = Some(secret_from("GITLAB_TOKEN"));
        let variables = [("GITLAB_TOKEN", "secret")];
        assert_eq!(token("https://gitlab.com/u", &variables), secret);
        assert_eq!(token("https://evil.example.com/u", &variables), None);
        assert_eq!(token("https://github.com/u", &variables), None);

        let host = ("GITLAB_HOST", "https://Git.example.com/");
        let variables = [("GITLAB_TOKEN", "secret"), host];
        assert_eq!(token("https://git.example.com/u", &variables), secret);
        assert_eq!(token("http://git.example.com/u", &variables), None);
        assert_eq!(token("https://gitlab.com/u", &variables), None);
    }

    fn ask(script: &str) -> Option<String> {
        ask_helper(Command::new("sh").args(["-c", script]), "git.example.com").unwrap()
    }

    #[test]
    fn a_login_is_read_like_git_does() {
        let script = "grep -qx host=git.example.com || exit 1
                      echo noise >&2; echo username=me; echo password=a=b";
        assert_eq!(ask(script), Some("a=b".to_string()));
    }

    #[test]
    fn without_a_login_there_is_no_token() {
        assert_eq!(ask("cat > /dev/null; exit 1"), None);
        assert_eq!(ask("cat > /dev/null; echo password="), None);
        assert_eq!(ask("cat"), None);
        assert!(ask_helper(&mut Command::new("/nonexistent/gh"), "x").is_err());
    }

    #[test]
    fn a_login_is_not_used_without_https() {
        let profile = "http://git.example.com/u".parse().unwrap();
        assert!(Token::from_login(&profile).is_none());
    }
}
