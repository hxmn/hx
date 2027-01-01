//! Which repositories a profile has.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::api::{Answer, ApiError, read_answer, send_request};
use crate::profile::{Forge, Profile};
use crate::token::Token;

/// A repository on a forge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteRepository {
    /// Its name in an address. It comes from the server and can be anything.
    pub name: String,
    /// Where to clone it from over HTTPS.
    pub https_url: String,
    /// Where to clone it from over SSH.
    pub ssh_url: String,
    /// Not everybody may read it.
    pub is_private: bool,
}

/// Asks the forge for all repositories that `profile` owns, sorted by name.
/// Private ones are among them if `token` may see them.
///
/// # Errors
///
/// Fails when the forge cannot be reached, does not know the user or refuses
/// to answer.
pub fn list_repositories(
    profile: &Profile,
    token: Option<&Token>,
) -> Result<Vec<RemoteRepository>, ApiError> {
    let client = Client {
        profile,
        token,
        send: &|path| send_request(profile, token, path),
    };
    match profile.forge {
        Forge::GitHub => {
            let endpoint = client.github_endpoint()?;
            client.read_pages::<GitHubRepository>(&endpoint)
        }
        Forge::GitLab => {
            let endpoint = format!("/users/{}/projects?simple=true", profile.user);
            client.read_pages::<GitLabProject>(&endpoint)
        }
    }
}

struct Client<'a> {
    profile: &'a Profile,
    token: Option<&'a Token>,
    send: &'a dyn Fn(&str) -> Result<Answer, ApiError>,
}

impl Client<'_> {
    fn read<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        read_answer(self.profile, self.token, &(self.send)(path)?)
    }

    fn github_endpoint(&self) -> Result<String, ApiError> {
        let user = &self.profile.user;
        let public = format!("/users/{user}/repos?type=owner");
        if self.token.is_none() {
            return Ok(public);
        }
        let account: GitHubAccount = self.read(&format!("/users/{user}"))?;
        if account.kind == "Organization" {
            return Ok(format!("/orgs/{user}/repos?type=all"));
        }
        // The token of an app has no owner: docs/specs/SPEC-0009-forges.md
        let owner: GitHubAccount = match self.read("/user") {
            Err(ApiError::Refused { status: 403, .. }) => return Ok(public),
            owner => owner?,
        };
        Ok(if owner.login.eq_ignore_ascii_case(user) {
            "/user/repos?affiliation=owner".to_string()
        } else {
            public
        })
    }

    fn read_pages<T>(&self, endpoint: &str) -> Result<Vec<RemoteRepository>, ApiError>
    where
        T: DeserializeOwned + Into<RemoteRepository>,
    {
        let mut found = BTreeMap::new();
        let mut page = 1;
        loop {
            let known = found.len();
            let entries: Vec<T> = self.read(&format!("{endpoint}&per_page=100&page={page}"))?;
            for entry in entries {
                let repo: RemoteRepository = entry.into();
                found.insert(repo.name.clone(), repo);
            }
            // A short page need not be the last: docs/adrs/ADR-0017-clone-listing-and-safety.md
            if found.len() == known {
                return Ok(found.into_values().collect());
            }
            page += 1;
        }
    }
}

#[derive(Deserialize)]
struct GitHubAccount {
    login: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct GitHubRepository {
    name: String,
    clone_url: String,
    ssh_url: String,
    private: bool,
}

impl From<GitHubRepository> for RemoteRepository {
    fn from(repository: GitHubRepository) -> Self {
        Self {
            name: repository.name,
            https_url: repository.clone_url,
            ssh_url: repository.ssh_url,
            is_private: repository.private,
        }
    }
}

#[derive(Deserialize)]
struct GitLabProject {
    path: String,
    http_url_to_repo: String,
    ssh_url_to_repo: String,
    visibility: Option<String>,
}

impl From<GitLabProject> for RemoteRepository {
    fn from(project: GitLabProject) -> Self {
        Self {
            name: project.path,
            https_url: project.http_url_to_repo,
            ssh_url: project.ssh_url_to_repo,
            is_private: project.visibility.as_deref() != Some("public"),
        }
    }
}

#[cfg(test)]
mod tests;
