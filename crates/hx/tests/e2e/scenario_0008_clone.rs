//! End-to-end tests of `hx clone`, against a server on this machine.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use predicates::prelude::*;
use tempfile::TempDir;

const GIT_ENV: &[(&str, &str)] = &[
    ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ("GIT_CONFIG_NOSYSTEM", "1"),
    ("GIT_AUTHOR_NAME", "t"),
    ("GIT_AUTHOR_EMAIL", "t@example.com"),
    ("GIT_COMMITTER_NAME", "t"),
    ("GIT_COMMITTER_EMAIL", "t@example.com"),
];

struct Fixture {
    temp_dir: TempDir,
    host: String,
    requests: Arc<Mutex<Vec<String>>>,
}

fn is_installed(program: &str) -> bool {
    Process::new(program).arg("--version").output().is_ok()
}

fn git(dir: &Path, args: &[&str]) -> Result<()> {
    let output = Process::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .envs(GIT_ENV.iter().copied())
        .output()?;
    assert!(output.status.success(), "git {args:?}: {output:?}");
    Ok(())
}

fn fixture() -> Result<Option<Fixture>> {
    if !is_installed("git") || !is_installed("curl") {
        eprintln!("git or curl not installed; skipping");
        return Ok(None);
    }
    let temp_dir = tempfile::tempdir()?;
    let served = temp_dir.path().join("served");
    let source = temp_dir.path().join("source");
    fs::create_dir_all(&served)?;
    fs::create_dir_all(&source)?;
    git(&source, &["init", "-q", "-b", "main"])?;
    fs::write(source.join("file"), "text\n")?;
    git(&source, &["add", "file"])?;
    git(&source, &["commit", "-q", "-m", "x"])?;

    let listener = TcpListener::bind("127.0.0.1:0")?;
    let host = listener.local_addr()?.to_string();
    let mut projects = Vec::new();
    for name in ["one", "two"] {
        let bare = format!("{name}.git");
        git(&served, &["clone", "-q", "--bare", "../source", &bare])?;
        git(&served.join(&bare), &["update-server-info"])?;
        projects.push(serde_json::json!({
            "path": name,
            "name": format!("The {name}"),
            "http_url_to_repo": format!("http://{host}/{bare}"),
            "ssh_url_to_repo": format!("git@{host}:{bare}"),
            "visibility": "public",
        }));
    }
    let list = serde_json::to_string(&projects)?;
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (served, list, seen) = (served.clone(), list.clone(), Arc::clone(&seen));
            std::thread::spawn(move || answer(&stream, &served, &list, &seen));
        }
    });
    Ok(Some(Fixture {
        temp_dir,
        host,
        requests,
    }))
}

fn answer(
    mut stream: &TcpStream,
    served: &Path,
    list: &str,
    requests: &Mutex<Vec<String>>,
) -> Result<()> {
    let mut head = Vec::new();
    for line in BufReader::new(stream).lines() {
        let line = line?;
        if line.is_empty() {
            break;
        }
        head.push(line);
    }
    let target = head.first().and_then(|line| line.split(' ').nth(1));
    let target = target.context("no request line")?.to_string();
    if let Ok(mut requests) = requests.lock() {
        requests.push(head.join("\n"));
    }
    let path = target.split('?').next().unwrap_or_default();
    let (status, body) = if path == "/api/v4/users/u/projects" {
        let is_first = target.ends_with("&page=1");
        let page = if is_first { list } else { "[]" };
        (200, page.as_bytes().to_vec())
    } else if path.starts_with("/api/") {
        (404, br#"{"message":"404 User Not Found"}"#.to_vec())
    } else {
        match fs::read(served.join(path.trim_start_matches('/'))) {
            Ok(body) => (200, body),
            Err(_) => (404, Vec::new()),
        }
    };
    let length = body.len();
    write!(
        stream,
        "HTTP/1.1 {status} X\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
    )?;
    stream.write_all(&body)?;
    Ok(())
}

impl Fixture {
    fn path(&self, name: &str) -> PathBuf {
        self.temp_dir.path().join(name)
    }

    fn clone(&self, user: &str, args: &[&str]) -> Result<assert_cmd::Command> {
        let mut command = clone(self.temp_dir.path())?;
        command
            .arg(format!("http://{}/{user}", self.host))
            .args(args);
        Ok(command)
    }
}

fn clone(dir: &Path) -> Result<assert_cmd::Command> {
    let mut command = assert_cmd::Command::cargo_bin("hx")?;
    command
        .arg("clone")
        .current_dir(dir)
        .env("XDG_CONFIG_HOME", dir.join("no-config"))
        .env("NO_PROXY", "*")
        .envs(GIT_ENV.iter().copied());
    for name in [
        "HX_CONFIG",
        "GH_TOKEN",
        "GITHUB_TOKEN",
        "GITLAB_TOKEN",
        "GITLAB_HOST",
    ] {
        command.env_remove(name);
    }
    Ok(command)
}

#[test]
fn clones_what_is_missing_and_skips_the_rest() {
    let Some(fixture) = fixture().unwrap() else {
        return;
    };
    fixture
        .clone("u", &["a/b"])
        .unwrap()
        .assert()
        .success()
        .stderr("")
        .stdout(
            "STATUS  REPOSITORY\ncloned  a/b/one\ncloned  a/b/two\n\n2 repositories: 2 cloned.\n",
        );
    let file = fixture.path("a/b/one/file");
    assert_eq!(fs::read_to_string(&file).unwrap(), "text\n");

    fs::write(&file, "mine\n").unwrap();
    fixture
        .clone("u", &["a/b"])
        .unwrap()
        .assert()
        .success()
        .stdout("2 repositories: 2 skipped (already there).\n");
    assert_eq!(fs::read_to_string(&file).unwrap(), "mine\n");
}

#[test]
fn a_repository_that_fails_does_not_stop_the_others() {
    let Some(fixture) = fixture().unwrap() else {
        return;
    };
    fs::write(fixture.path("one"), "mine\n").unwrap();
    fixture
        .clone("u", &[])
        .unwrap()
        .assert()
        .code(1)
        .stdout(predicate::str::contains("failed  one\ncloned  two\n"))
        .stderr(predicate::str::contains("error: cannot clone one:\n"))
        .stderr(predicate::str::contains("already exists"));
    let kept = fs::read_to_string(fixture.path("one")).unwrap();
    assert_eq!(kept, "mine\n");
    assert!(fixture.path("two/file").is_file());
}

#[test]
fn json_lists_every_repository() {
    let Some(fixture) = fixture().unwrap() else {
        return;
    };
    let output = fixture
        .clone("u", &["--json"])
        .unwrap()
        .assert()
        .success()
        .stderr("")
        .get_output()
        .stdout
        .clone();
    let report: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(report["forge"], "gitlab");
    assert_eq!(report["host"], fixture.host.as_str());
    assert_eq!(report["user"], "u");
    let first = &report["repositories"][0];
    assert_eq!(first["name"], "one");
    assert_eq!(first["status"], "cloned");
    assert!(first["path"].as_str().unwrap().ends_with("/one"));
    let url = format!("http://{}/one.git", fixture.host);
    assert_eq!(first["url"], url.as_str());
    assert_eq!(first["private"], false);
    assert_eq!(report["summary"]["cloned"], 2);
}

#[test]
fn a_token_is_not_sent_without_https() {
    let Some(fixture) = fixture().unwrap() else {
        return;
    };
    fixture
        .clone("u", &[])
        .unwrap()
        .env("GITLAB_TOKEN", "secret")
        .env("GITLAB_HOST", &fixture.host)
        .assert()
        .success();
    let requests = fixture.requests.lock().unwrap().join("\n");
    assert!(requests.contains("/api/v4/users/u/projects"));
    assert!(!requests.to_lowercase().contains("authorization"));
    assert!(!requests.contains("secret"));
}

#[test]
fn an_unknown_user_is_an_error() {
    let Some(fixture) = fixture().unwrap() else {
        return;
    };
    fixture
        .clone("nobody", &["new"])
        .unwrap()
        .assert()
        .code(1)
        .stdout("")
        .stderr(predicate::str::contains("has no user \"nobody\""));
    assert!(!fixture.path("new").exists());
}

#[test]
fn a_link_to_something_else_is_a_usage_error() {
    let tmp = tempfile::tempdir().unwrap();
    for link in ["https://github.com/octocat/Hello-World", "octocat"] {
        clone(tmp.path())
            .unwrap()
            .arg(link)
            .assert()
            .code(2)
            .stderr(predicate::str::contains("expected the link to a profile"));
    }
}
