//! Reading the link to a profile.

use std::str::FromStr;

/// The kind of service a profile is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Forge {
    /// github.com
    GitHub,
    /// gitlab.com, or a GitLab server of somebody else.
    GitLab,
}

impl Forge {
    /// Its name as it is written.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::GitHub => "GitHub",
            Self::GitLab => "GitLab",
        }
    }

    /// The command line program of the forge, which knows the user's login.
    #[must_use]
    pub fn login_program(self) -> &'static str {
        match self {
            Self::GitHub => "gh",
            Self::GitLab => "glab",
        }
    }
}

/// A user or organization on a forge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    /// The kind of service.
    pub forge: Forge,
    /// Where it is, in lower case and with the port if the link has one.
    pub host: String,
    /// The link starts with `https`, or with neither `https` nor `http`.
    pub is_https: bool,
    /// The name of the user or organization.
    pub user: String,
}

/// The text is not the link to a profile.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("expected the link to a profile, such as https://github.com/octocat")]
pub struct ProfileError;

impl FromStr for Profile {
    type Err = ProfileError;

    fn from_str(link: &str) -> Result<Self, ProfileError> {
        let (scheme, rest) = match link.split_once("://") {
            Some((scheme, rest)) => (Some(scheme.to_ascii_lowercase()), rest),
            None => (None, link),
        };
        let address = rest.split(['?', '#']).next().unwrap_or_default();
        let (host, path) = address.split_once('/').ok_or(ProfileError)?;
        let host = host.to_ascii_lowercase();
        let is_https = match scheme.as_deref() {
            Some("https") => true,
            Some("http") => false,
            None if host.contains('.') => true,
            _ => return Err(ProfileError),
        };
        let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        let user = match segments.as_slice() {
            [user] | ["users" | "orgs", user, ..] => (*user).to_string(),
            _ => return Err(ProfileError),
        };
        if !is_host(&host) || !is_plain_name(&user) {
            return Err(ProfileError);
        }
        Ok(
            if matches!(host.as_str(), "github.com" | "www.github.com") {
                Self {
                    forge: Forge::GitHub,
                    host: "github.com".to_string(),
                    is_https: true,
                    user,
                }
            } else {
                Self {
                    forge: Forge::GitLab,
                    host,
                    is_https,
                    user,
                }
            },
        )
    }
}

impl Profile {
    /// Where the API of the forge is.
    pub(crate) fn api_url(&self) -> String {
        match self.forge {
            Forge::GitHub => "https://api.github.com".to_string(),
            Forge::GitLab => {
                let scheme = if self.is_https { "https" } else { "http" };
                format!("{scheme}://{}/api/v4", self.host)
            }
        }
    }
}

fn is_host(text: &str) -> bool {
    let is_allowed = |c: char| c.is_ascii_alphanumeric() || ".-:[]".contains(c);
    !text.is_empty() && text.chars().all(is_allowed)
}

/// The names forges allow, which are safe in an address and as a file name.
pub(crate) fn is_plain_name(text: &str) -> bool {
    let is_allowed = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
    !matches!(text, "" | "." | "..") && text.chars().all(is_allowed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(link: &str) -> Option<(Forge, String, String)> {
        let profile: Profile = link.parse().ok()?;
        Some((profile.forge, profile.api_url(), profile.user))
    }

    #[test]
    fn a_link_to_github_is_read_in_every_form() {
        for link in [
            "https://github.com/octocat",
            "http://github.com/octocat/",
            "github.com/octocat",
            "https://www.GitHub.com/octocat?tab=repositories",
            "https://github.com/orgs/octocat/repositories",
        ] {
            let api = "https://api.github.com".to_string();
            let expected = (Forge::GitHub, api, "octocat".to_string());
            assert_eq!(parse(link), Some(expected), "{link}");
        }
    }

    #[test]
    fn every_other_host_is_a_gitlab_server() {
        for (link, api) in [
            ("https://gitlab.com/a.b-c", "https://gitlab.com/api/v4"),
            (
                "https://gitlab.com/users/a.b-c/projects#top",
                "https://gitlab.com/api/v4",
            ),
            ("http://git:8080/a.b-c", "http://git:8080/api/v4"),
            ("http://[::1]:80/a.b-c", "http://[::1]:80/api/v4"),
        ] {
            let expected = (Forge::GitLab, api.to_string(), "a.b-c".to_string());
            assert_eq!(parse(link), Some(expected), "{link}");
        }
    }

    #[test]
    fn other_text_is_rejected() {
        for link in [
            "",
            "octocat",
            "octocat/Hello-World",
            "https://github.com",
            "https://github.com/",
            "https://github.com/octocat/Hello-World",
            "https://github.com/..",
            "https://github.com/a%2fb",
            "https://user:secret@gitlab.com/a",
            "git@github.com:octocat/Hello-World.git",
            "ssh://github.com/octocat",
            "file:///etc",
        ] {
            assert_eq!(parse(link), None, "{link}");
        }
    }
}
