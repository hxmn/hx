use hx_clone::{Forge, Outcome, Profile, Repository};
use serde::Serialize;

/// Every value of `forge` and `status`.
#[cfg(test)]
pub const DOCUMENTED_NAMES: &[&str] = &["github", "gitlab", "cloned", "skipped", "failed"];

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema_version: u32,
    pub forge: &'static str,
    pub host: String,
    pub user: String,
    pub repositories: Vec<RepositoryEntry>,
    pub summary: Summary,
}

#[derive(Debug, Serialize)]
pub struct RepositoryEntry {
    pub name: String,
    pub path: String,
    pub url: String,
    pub private: bool,
    pub status: &'static str,
    pub error: Option<String>,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub found: usize,
    pub private: usize,
    pub cloned: usize,
    pub skipped: usize,
    pub failed: usize,
}

impl Summary {
    pub fn new(repositories: &[Repository]) -> Self {
        let mut summary = Self {
            found: repositories.len(),
            private: repositories.iter().filter(|repo| repo.is_private).count(),
            ..Self::default()
        };
        for repo in repositories {
            *match repo.outcome {
                Outcome::Cloned => &mut summary.cloned,
                Outcome::Skipped => &mut summary.skipped,
                Outcome::Failed { .. } => &mut summary.failed,
            } += 1;
        }
        summary
    }
}

impl Report {
    pub fn new(profile: &Profile, repositories: &[Repository], summary: Summary) -> Self {
        Self {
            schema_version: 1,
            forge: match profile.forge {
                Forge::GitHub => "github",
                Forge::GitLab => "gitlab",
            },
            host: profile.host.clone(),
            user: profile.user.clone(),
            repositories: repositories.iter().map(repository_entry).collect(),
            summary,
        }
    }
}

/// The word for an outcome, in the table and in the report.
pub fn status_name(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::Cloned => "cloned",
        Outcome::Skipped => "skipped",
        Outcome::Failed { .. } => "failed",
    }
}

fn repository_entry(repository: &Repository) -> RepositoryEntry {
    RepositoryEntry {
        name: repository.name.clone(),
        path: repository.path.to_string_lossy().into_owned(),
        url: repository.url.clone(),
        private: repository.is_private,
        status: status_name(&repository.outcome),
        error: match &repository.outcome {
            Outcome::Failed { message } => Some(message.clone()),
            _ => None,
        },
    }
}
