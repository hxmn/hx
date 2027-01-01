use super::*;

fn repo(name: &str) -> RemoteRepository {
    RemoteRepository {
        name: name.to_string(),
        https_url: "/nonexistent/repository".to_string(),
        ssh_url: "ext::touch owned".to_string(),
        is_private: false,
    }
}

fn options(protocol: Protocol) -> CloneOptions {
    CloneOptions {
        protocol,
        login: None,
    }
}

fn outcome_of(dir: &Path, name: &str, protocol: Protocol) -> Option<Outcome> {
    let repos = match clone_all(&[repo(name)], dir, &options(protocol), &|| ()) {
        Err(CloneError::Git(_)) => {
            eprintln!("git not installed; skipping");
            return None;
        }
        repos => repos.unwrap(),
    };
    Some(repos.into_iter().next().unwrap().outcome)
}

#[test]
fn an_existing_repository_is_skipped() {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("new/there/.git")).unwrap();
    let url = "https://example.invalid/there";
    assert_eq!(
        clone(&tmp.path().join("new"), "there", url, None),
        Outcome::Skipped
    );
}

#[test]
fn names_that_leave_the_directory_are_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let url = "https://example.invalid/x";
    for name in ["", ".", "..", "../x", "/x", "a/b", ".git", ".GIT", "a\nb"] {
        let Outcome::Failed { message } = clone(tmp.path(), name, url, None) else {
            panic!("{name:?} was accepted");
        };
        assert_eq!(message, "the name is not safe for a directory");
    }
}

#[test]
fn addresses_that_are_not_remote_are_refused() {
    let tmp = tempfile::tempdir().unwrap();
    for protocol in [Protocol::Https, Protocol::Ssh] {
        let Some(outcome) = outcome_of(tmp.path(), "x", protocol) else {
            return;
        };
        let message = "the address is neither HTTPS nor SSH".to_string();
        assert_eq!(outcome, Outcome::Failed { message });
    }
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
}

#[test]
fn remote_addresses_are_told_from_others() {
    for url in [
        "https://github.com/a/b.git",
        "http://git:8080/a/b.git",
        "ssh://git@example.com:2222/a/b.git",
        "git@github.com:a/b.git",
    ] {
        assert!(is_remote_url(url), "{url}");
    }
    for url in [
        "",
        "/etc",
        "../x",
        "file:///etc",
        "ext::sh -c x@y",
        "--upload-pack=x",
        "./a@b:c",
    ] {
        assert!(!is_remote_url(url), "{url}");
    }
}

#[test]
fn a_directory_that_cannot_be_created_is_an_error() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("file");
    fs::write(&file, "").unwrap();
    let result = clone_all(&[], &file.join("dir"), &options(Protocol::Https), &|| ());
    assert!(matches!(
        result,
        Err(CloneError::Directory { .. } | CloneError::Git(_))
    ));
}

#[test]
fn only_private_repositories_ask_the_login() {
    let login = Some(("github.com".to_string(), "gh"));
    let with_login = CloneOptions {
        login,
        ..options(Protocol::Https)
    };
    let mut repo = repo("x");
    assert_eq!(helper_config(&repo, &with_login), None);
    repo.is_private = true;
    assert_eq!(
        helper_config(&repo, &with_login).as_deref(),
        Some("credential.https://github.com.helper=!gh auth git-credential")
    );
    assert_eq!(helper_config(&repo, &options(Protocol::Https)), None);
}
