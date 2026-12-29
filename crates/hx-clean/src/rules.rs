//! Rules that say which directories are regenerable (ADR-0004).

use std::collections::HashSet;
use std::path::Path;

use serde::Deserialize;

use crate::builtin;

/// Version-control directories: never entered and never offered.
pub const VCS_DIRS: &[&str] = &[".git", ".hg", ".svn", ".jj"];

/// A directory name list plus the marker files that confirm a match.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// Unique name, used in reports and in `clean.disable`.
    pub name: String,
    /// Names of the directories the rule claims.
    pub dirs: Vec<String>,
    /// File names expected next to the directory: exact, or `*suffix`.
    #[serde(default)]
    pub markers: Vec<String>,
    /// File names expected directly inside the directory: exact only.
    #[serde(default)]
    pub inner_markers: Vec<String>,
}

/// The `[clean]` section of the config file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CleanConfig {
    /// Built-in rule names to turn off.
    #[serde(default)]
    pub disable: Vec<String>,
    /// Extra rules, checked before the built-in ones.
    #[serde(default)]
    pub rules: Vec<Rule>,
}

/// What is wrong with a list of rules or the `[clean]` section.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RuleError {
    /// `clean.disable` names a rule that is not built in.
    #[error("unknown built-in rule \"{name}\" in clean.disable; valid names: {valid}")]
    UnknownDisabled {
        /// The unknown name.
        name: String,
        /// The built-in names, joined by commas.
        valid: String,
    },
    /// Two rules have this name.
    #[error("duplicate clean rule name \"{0}\"")]
    DuplicateName(String),
    /// A rule could never match, or could match too much.
    #[error("invalid clean rule \"{name}\": {reason}")]
    InvalidRule {
        /// The name of the rule.
        name: String,
        /// What is wrong with it.
        reason: String,
    },
}

/// A validated, ordered list of rules.
#[derive(Debug, Clone)]
pub struct RuleSet {
    rules: Vec<Rule>,
}

/// `pattern` is an exact file name, or `*suffix`.
#[must_use]
pub fn marker_matches(pattern: &str, file_name: &str) -> bool {
    match pattern.strip_prefix('*') {
        Some(suffix) => file_name.len() > suffix.len() && file_name.ends_with(suffix),
        None => pattern == file_name,
    }
}

impl RuleSet {
    /// The error names the first rule that is not valid.
    ///
    /// # Errors
    ///
    /// Fails on the first rule that is invalid or repeats a name.
    pub fn new(rules: Vec<Rule>) -> Result<Self, RuleError> {
        let mut seen = HashSet::new();
        for rule in &rules {
            validate(rule)?;
            if !seen.insert(rule.name.as_str()) {
                return Err(RuleError::DuplicateName(rule.name.clone()));
            }
        }
        Ok(Self { rules })
    }

    /// The rules that hx ships.
    #[must_use]
    #[expect(
        clippy::missing_panics_doc,
        reason = "a unit test proves that the built-in rules are valid"
    )]
    pub fn from_builtin() -> Self {
        Self::new(builtin::rules()).expect("built-in rules are valid")
    }

    /// The config's own rules first, then the built-in rules not disabled.
    ///
    /// # Errors
    ///
    /// Fails when `disable` names an unknown rule, or when the config's own
    /// rules are invalid or reuse a name.
    pub fn from_config(config: &CleanConfig) -> Result<Self, RuleError> {
        for name in &config.disable {
            if !builtin::names().any(|b| b == name) {
                return Err(RuleError::UnknownDisabled {
                    name: name.clone(),
                    valid: builtin::names().collect::<Vec<_>>().join(", "),
                });
            }
        }
        let mut rules = config.rules.clone();
        rules.extend(
            builtin::rules()
                .into_iter()
                .filter(|rule| !config.disable.contains(&rule.name)),
        );
        Self::new(rules)
    }

    /// The rules in the order they are tried.
    #[must_use]
    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    /// The first rule that claims a directory called `dir_name`, given the
    /// names of the non-directory entries next to it (`sibling_files`) and
    /// the directory's own path (for inner markers).
    #[must_use]
    pub fn match_dir(
        &self,
        dir_name: &str,
        sibling_files: &[String],
        dir_path: &Path,
    ) -> Option<&Rule> {
        self.rules.iter().find(|rule| {
            rule.dirs.iter().any(|d| d == dir_name)
                && (rule
                    .markers
                    .iter()
                    .any(|m| sibling_files.iter().any(|f| marker_matches(m, f)))
                    || rule
                        .inner_markers
                        .iter()
                        .any(|m| dir_path.join(m).symlink_metadata().is_ok()))
        })
    }
}

fn validate(rule: &Rule) -> Result<(), RuleError> {
    let invalid = |reason: String| RuleError::InvalidRule {
        name: rule.name.clone(),
        reason,
    };
    if rule.name.is_empty() {
        return Err(invalid("name is empty".into()));
    }
    if rule.dirs.is_empty() {
        return Err(invalid("dirs is empty".into()));
    }
    for dir in &rule.dirs {
        if dir.is_empty() || dir == "." || dir == ".." || has_separator(dir) {
            return Err(invalid(format!(
                "\"{dir}\" in dirs is not a plain directory name"
            )));
        }
        if VCS_DIRS.contains(&dir.as_str()) {
            return Err(invalid(format!(
                "\"{dir}\" in dirs is a version-control directory"
            )));
        }
    }
    if rule.markers.is_empty() && rule.inner_markers.is_empty() {
        return Err(invalid(
            "needs at least one entry in markers or inner_markers".into(),
        ));
    }
    for marker in &rule.markers {
        let body = marker.strip_prefix('*').unwrap_or(marker);
        if body.is_empty() || has_separator(marker) || body.contains('*') {
            return Err(invalid(format!(
                "\"{marker}\" in markers must be a file name or *suffix"
            )));
        }
    }
    for marker in &rule.inner_markers {
        if marker.is_empty() || has_separator(marker) || marker.contains('*') {
            return Err(invalid(format!(
                "\"{marker}\" in inner_markers must be a plain file name"
            )));
        }
    }
    Ok(())
}

fn has_separator(text: &str) -> bool {
    text.contains('/') || text.contains('\\')
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn rule(name: &str, dirs: &[&str], markers: &[&str], inner: &[&str]) -> Rule {
        let v = |x: &[&str]| x.iter().map(ToString::to_string).collect();
        Rule {
            name: name.into(),
            dirs: v(dirs),
            markers: v(markers),
            inner_markers: v(inner),
        }
    }

    fn files(names: &[&str]) -> Vec<String> {
        names.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_marker_is_an_exact_name_or_a_suffix() {
        assert!(marker_matches("Cargo.toml", "Cargo.toml"));
        assert!(!marker_matches("Cargo.toml", "cargo.toml"));
        assert!(marker_matches("*.csproj", "app.csproj"));
        assert!(!marker_matches("*.csproj", ".csproj"));
        assert!(!marker_matches("*.csproj", "app.csproj.bak"));
    }

    #[test]
    fn builtin_rules_are_valid() {
        let set = RuleSet::new(builtin::rules()).unwrap();
        assert_eq!(set.rules().len(), 19);
        assert_eq!(RuleSet::from_builtin().rules().len(), 19);
    }

    #[test]
    fn matches_sibling_marker() {
        let set = RuleSet::from_builtin();
        let found = set.match_dir("target", &files(&["Cargo.toml"]), Path::new("/x/target"));
        assert_eq!(found.map(|r| r.name.as_str()), Some("rust"));
        let found = set.match_dir("obj", &files(&["app.csproj"]), Path::new("/x/obj"));
        assert_eq!(found.map(|r| r.name.as_str()), Some("dotnet"));
    }

    #[test]
    fn matches_inner_marker() {
        let tmp = tempfile::tempdir().unwrap();
        let venv = tmp.path().join(".venv");
        fs::create_dir(&venv).unwrap();
        let set = RuleSet::from_builtin();
        assert!(set.match_dir(".venv", &[], &venv).is_none());
        fs::write(venv.join("pyvenv.cfg"), "home = /usr\n").unwrap();
        let found = set.match_dir(".venv", &[], &venv);
        assert_eq!(found.map(|r| r.name.as_str()), Some("python-venv"));
    }

    #[test]
    fn a_directory_without_a_marker_does_not_match() {
        let set = RuleSet::from_builtin();
        assert!(
            set.match_dir("target", &files(&["README.md"]), Path::new("/x/target"))
                .is_none()
        );
        assert!(
            set.match_dir("src", &files(&["Cargo.toml"]), Path::new("/x/src"))
                .is_none()
        );
    }

    #[test]
    fn first_rule_wins() {
        let set = RuleSet::from_builtin();
        let found = set.match_dir(
            "target",
            &files(&["pom.xml", "Cargo.toml"]),
            Path::new("/x/target"),
        );
        assert_eq!(found.map(|r| r.name.as_str()), Some("rust"));
    }

    #[test]
    fn config_disables_a_builtin_rule() {
        let config = CleanConfig {
            disable: vec!["rust".into()],
            rules: vec![],
        };
        let set = RuleSet::from_config(&config).unwrap();
        assert_eq!(set.rules().len(), 18);
        assert!(set.rules().iter().all(|r| r.name != "rust"));
        let found = set.match_dir("target", &files(&["Cargo.toml"]), Path::new("/x/target"));
        assert!(found.is_none());
    }

    #[test]
    fn config_rule_is_checked_first() {
        let config = CleanConfig {
            disable: vec![],
            rules: vec![rule("mine", &["target"], &["Cargo.toml"], &[])],
        };
        let set = RuleSet::from_config(&config).unwrap();
        assert_eq!(set.rules()[0].name, "mine");
        let found = set.match_dir("target", &files(&["Cargo.toml"]), Path::new("/x/target"));
        assert_eq!(found.map(|r| r.name.as_str()), Some("mine"));
    }

    #[test]
    fn unknown_disable_name_is_error() {
        let config = CleanConfig {
            disable: vec!["cobol".into()],
            rules: vec![],
        };
        let err = RuleSet::from_config(&config).unwrap_err();
        assert!(matches!(err, RuleError::UnknownDisabled { .. }), "{err:?}");
        assert!(err.to_string().contains("rust, maven"), "{err}");
    }

    #[test]
    fn duplicate_name_is_error() {
        let config = CleanConfig {
            disable: vec![],
            rules: vec![rule("rust", &["out"], &["x"], &[])],
        };
        let err = RuleSet::from_config(&config).unwrap_err();
        assert_eq!(err, RuleError::DuplicateName("rust".into()));
        let config = CleanConfig {
            disable: vec!["rust".into()],
            rules: vec![rule("rust", &["out"], &["x"], &[])],
        };
        assert!(RuleSet::from_config(&config).is_ok());
    }

    #[test]
    fn invalid_rules_are_rejected() {
        let bad = [
            rule("", &["out"], &["x"], &[]),
            rule("r", &[], &["x"], &[]),
            rule("r", &[""], &["x"], &[]),
            rule("r", &["a/b"], &["x"], &[]),
            rule("r", &["a\\b"], &["x"], &[]),
            rule("r", &["."], &["x"], &[]),
            rule("r", &[".."], &["x"], &[]),
            rule("r", &[".git"], &["x"], &[]),
            rule("r", &[".jj"], &["x"], &[]),
            rule("r", &["out"], &[], &[]),
            rule("r", &["out"], &[""], &[]),
            rule("r", &["out"], &["a/b"], &[]),
            rule("r", &["out"], &["*"], &[]),
            rule("r", &["out"], &["**.x"], &[]),
            rule("r", &["out"], &["a*b"], &[]),
            rule("r", &["out"], &[], &[""]),
            rule("r", &["out"], &[], &["a/b"]),
            rule("r", &["out"], &[], &["*.cfg"]),
        ];
        for rule in bad {
            let result = RuleSet::new(vec![rule.clone()]);
            assert!(
                matches!(result, Err(RuleError::InvalidRule { .. })),
                "accepted {rule:?}"
            );
        }
        let good = [
            rule("r", &["out"], &["*.x"], &[]),
            rule("r", &["out"], &[], &["CACHEDIR.TAG"]),
        ];
        for rule in good {
            assert!(
                RuleSet::new(vec![rule.clone()]).is_ok(),
                "rejected {rule:?}"
            );
        }
    }

    #[test]
    fn clean_config_parses_from_toml() {
        let text = "disable = [\"dotnet\"]\n\n[[rules]]\nname = \"my-cache\"\ndirs = [\".my-cache\"]\nmarkers = [\"my-tool.toml\"]\n";
        let config: CleanConfig = toml::from_str(text).unwrap();
        assert_eq!(config.disable, ["dotnet"]);
        assert_eq!(config.rules.len(), 1);
        assert_eq!(config.rules[0].name, "my-cache");
        assert_eq!(config.rules[0].inner_markers, Vec::<String>::new());

        let with_unknown = format!("colour = true\n{text}");
        assert!(toml::from_str::<CleanConfig>(&with_unknown).is_err());
    }
}
