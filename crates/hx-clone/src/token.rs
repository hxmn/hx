//! Tokens from the environment (ADR-0017).

use crate::profile::{Forge, Profile};

/// A secret that shows the forge who is asking.
pub struct Token {
    /// The environment variable it is from.
    pub variable: &'static str,
    pub(crate) secret: String,
}

impl Token {
    /// The token that may be sent to the forge of `profile`, if there is one.
    /// `read_variable` returns the value of an environment variable.
    pub fn for_profile(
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
            Some(Self { variable, secret })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(link: &str, variables: &[(&str, &str)]) -> Option<(&'static str, String)> {
        let read = |name: &str| {
            let found = variables.iter().find(|(variable, _)| *variable == name)?;
            Some(found.1.to_string())
        };
        let token = Token::for_profile(&link.parse().unwrap(), &read)?;
        Some((token.variable, token.secret))
    }

    #[test]
    fn github_tokens_go_only_to_github() {
        let variables = [("GH_TOKEN", " "), ("GITHUB_TOKEN", "secret\n")];
        assert_eq!(
            token("https://github.com/u", &variables),
            Some(("GITHUB_TOKEN", "secret".to_string()))
        );
        assert_eq!(token("https://gitlab.com/u", &variables), None);
    }

    #[test]
    fn a_gitlab_token_goes_only_to_its_host() {
        let secret = Some(("GITLAB_TOKEN", "secret".to_string()));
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
}
