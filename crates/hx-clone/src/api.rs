//! One request to the API of a forge, sent with curl (ADR-0017).

use std::io::{self, Write};
use std::process::{Command, Stdio};

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::profile::{Forge, Profile};
use crate::token::{Token, TokenSource};

const CURL_ARGS: &[&str] = &[
    // It must be first: docs/specs/SPEC-0009-forges.md
    "-q",
    "--silent",
    "--show-error",
    "--globoff",
    "--proto",
    "=https,http",
    "--connect-timeout",
    "30",
    "--max-time",
    "120",
    "--write-out",
    "\n%{http_code}",
];

/// Why a forge did not say which repositories there are.
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    /// curl is missing or cannot be started.
    #[error("cannot run curl")]
    Curl(#[source] io::Error),
    /// There is no connection to the forge.
    #[error("cannot reach {host}: {message}")]
    Unreachable {
        /// The host of the profile.
        host: String,
        /// What curl said.
        message: String,
    },
    /// The forge does not know the user.
    #[error("{host} has no user \"{user}\"{}", group_hint(*forge))]
    NoUser {
        /// The kind of service.
        forge: Forge,
        /// The host of the profile.
        host: String,
        /// The name in the link.
        user: String,
    },
    /// The token is wrong or has expired.
    #[error("{}", bad_token_text(*origin, host))]
    BadToken {
        /// Where it is from.
        origin: TokenSource,
        /// The host of the profile.
        host: String,
    },
    /// The forge refused, for example because of too many requests.
    #[error("{host} refused with status {status}: {message}")]
    Refused {
        /// The host of the profile.
        host: String,
        /// The HTTP status.
        status: u16,
        /// What the forge said.
        message: String,
    },
    /// Something else is running there.
    #[error("{host} does not answer like {} (status {status})", forge.title())]
    Unexpected {
        /// The host of the profile.
        host: String,
        /// What was expected there.
        forge: Forge,
        /// The HTTP status.
        status: u16,
    },
}

/// The status and the body of an answer.
pub type Answer = (u16, String);

/// Sends a GET request for `path` to the forge of `profile`.
pub fn send_request(
    profile: &Profile,
    token: Option<&Token>,
    path: &str,
) -> Result<Answer, ApiError> {
    let mut command = Command::new("curl");
    command
        .args(CURL_ARGS)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let config = match token {
        Some(token) => token_config(token).ok_or_else(|| bad_token(profile, token))?,
        None => String::new(),
    };
    let mut child = command
        .args(["--config", "-"])
        .arg(format!("{}{path}", profile.api_url()))
        .stdin(Stdio::piped())
        .spawn()
        .map_err(ApiError::Curl)?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(config.as_bytes()).map_err(ApiError::Curl)?;
    }
    let output = child.wait_with_output().map_err(ApiError::Curl)?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(ApiError::Unreachable {
            host: profile.host.clone(),
            message,
        });
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let (body, status) = text.rsplit_once('\n').unwrap_or_default();
    Ok((status.parse().unwrap_or_default(), body.to_string()))
}

// Other users see arguments, but not stdin: docs/adrs/ADR-0017-clone-listing-and-safety.md
fn token_config(token: &Token) -> Option<String> {
    let is_allowed = |c: char| c.is_ascii_graphic() && !"\"\\".contains(c);
    let secret = &token.secret;
    secret
        .chars()
        .all(is_allowed)
        .then(|| format!("header = \"Authorization: Bearer {secret}\"\n"))
}

/// Reads the JSON in a successful answer, or the error in any other.
pub fn read_answer<T: DeserializeOwned>(
    profile: &Profile,
    token: Option<&Token>,
    (status, body): &Answer,
) -> Result<T, ApiError> {
    let host = profile.host.clone();
    let status = *status;
    let unexpected = || ApiError::Unexpected {
        host: host.clone(),
        forge: profile.forge,
        status,
    };
    if status == 200 {
        return serde_json::from_str(body).map_err(|_| unexpected());
    }
    if let (401, Some(token)) = (status, token) {
        return Err(bad_token(profile, token));
    }
    let message = error_message(body).ok_or_else(unexpected)?;
    Err(if status == 404 {
        ApiError::NoUser {
            forge: profile.forge,
            host,
            user: profile.user.clone(),
        }
    } else {
        ApiError::Refused {
            host,
            status,
            message,
        }
    })
}

fn group_hint(forge: Forge) -> &'static str {
    match forge {
        Forge::GitHub => "",
        Forge::GitLab => " (hx does not clone groups)",
    }
}

fn bad_token_text(origin: TokenSource, host: &str) -> String {
    match origin {
        TokenSource::Variable(name) => format!("the token in {name} is not valid for {host}"),
        TokenSource::Login(program) => format!(
            "the login of {program} is not valid for {host}: \
             run `{program} auth login --hostname {host}`"
        ),
    }
}

fn bad_token(profile: &Profile, token: &Token) -> ApiError {
    ApiError::BadToken {
        origin: token.source,
        host: profile.host.clone(),
    }
}

fn error_message(body: &str) -> Option<String> {
    let answer: Value = serde_json::from_str(body).ok()?;
    let message = answer.get("message").or_else(|| answer.get("error"))?;
    Some(message.as_str()?.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(link: &str, token: Option<&Token>, status: u16, body: &str) -> String {
        let profile = link.parse().unwrap();
        match read_answer::<Vec<u8>>(&profile, token, &(status, body.to_string())) {
            Ok(list) => format!("{list:?}"),
            Err(err) => err.to_string(),
        }
    }

    #[test]
    fn an_answer_is_a_list_or_an_error() {
        let github = "https://github.com/u";
        assert_eq!(read(github, None, 200, "[1]"), "[1]");
        assert_eq!(
            read(github, None, 404, r#"{"message":"Not Found"}"#),
            "github.com has no user \"u\""
        );
        let gitlab = "https://gitlab.com/u";
        assert_eq!(
            read(gitlab, None, 404, r#"{"message":"404 User Not Found"}"#),
            "gitlab.com has no user \"u\" (hx does not clone groups)"
        );
        assert_eq!(
            read(
                github,
                None,
                403,
                r#"{"message":"API rate limit exceeded"}"#
            ),
            "github.com refused with status 403: API rate limit exceeded"
        );
        let bad_token = |source| {
            let secret = "x".into();
            read(github, Some(&Token { source, secret }), 401, "{}")
        };
        assert_eq!(
            bad_token(TokenSource::Variable("GH_TOKEN")),
            "the token in GH_TOKEN is not valid for github.com"
        );
        assert_eq!(
            bad_token(TokenSource::Login("gh")),
            "the login of gh is not valid for github.com: \
             run `gh auth login --hostname github.com`"
        );
    }

    #[test]
    fn a_host_that_is_no_gitlab_server_is_named() {
        for (status, body) in [(200, "<html>"), (404, "Not found."), (502, "")] {
            assert_eq!(
                read("https://example.com/u", None, status, body),
                format!("example.com does not answer like GitLab (status {status})")
            );
        }
    }

    #[test]
    fn a_token_cannot_add_options_for_curl() {
        let config = |secret: &str| {
            token_config(&Token {
                source: TokenSource::Login("gh"),
                secret: secret.into(),
            })
        };
        assert_eq!(
            config("gh_x-1").unwrap(),
            "header = \"Authorization: Bearer gh_x-1\"\n"
        );
        assert_eq!(config("x\"\noutput = y"), None);
        assert_eq!(config("x\\"), None);
    }
}
