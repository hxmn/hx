//! Gets the server helper running at the other end of an ssh connection
//! (`docs/specs/SPEC-0006-shuttle-protocol.md`).

use std::io;
use std::net::IpAddr;
use std::sync::Arc;

use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// The hidden subcommand that runs on the server.
pub const SERVER_SUBCOMMAND: &str = "__shuttle-server";

// Login scripts may print anything before it: docs/specs/SPEC-0002-ssh.md
const MARKER: &str = "hx-shuttle: ";

const MAX_NOISE: u64 = 64 * 1024;

// No single quote, backslash, exclamation mark or line break: docs/specs/SPEC-0002-ssh.md
const SCRIPT: &str = concat!(
    r#"umask 077; m="hx-shuttle:"; "#,
    r#"echo "$m system $(uname -s) $(uname -m)"; "#,
    r#"read -r key size || exit 1; "#,
    r#"d="$HOME/.cache/hx/shuttle/$key"; f="$d/hx"; "#,
    r#"if [ -x "$f" ]; then echo "$m have"; else "#,
    r#"mkdir -p "$d" || { echo "$m failed cannot create $d"; exit 1; }; "#,
    r#"echo "$m need"; "#,
    r#"head -c "$size" > "$f.$$"; "#,
    r#"if [ "$(wc -c < "$f.$$" | tr -d " ")" = "$size" ] && chmod 700 "$f.$$" "#,
    r#"&& mv -f "$f.$$" "$f"; then :; "#,
    r#"else rm -f "$f.$$"; echo "$m failed cannot store hx in $d"; exit 1; fi; fi; "#,
    r#""$f" --version > /dev/null 2>&1 "#,
    r#"|| { echo "$m failed $f does not run: is the home directory mounted noexec?"; exit 1; }; "#,
    r#"echo "$m run"; exec "$f" ARGS"#,
);

/// Why the server helper does not run.
#[derive(Debug, thiserror::Error)]
pub enum BootstrapError {
    /// ssh or the network failed.
    #[error("the connection broke")]
    Broken(#[from] io::Error),
    /// ssh ended without a word of the script.
    #[error("ssh ended before the server helper ran")]
    Ended,
    /// The script said something that it never says.
    #[error("unexpected answer from the server: {0}")]
    UnexpectedAnswer(String),
    /// The script gave up, and this is what it said.
    #[error("on the server: {0}")]
    GaveUp(String),
}

/// No release of hx runs on the server.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the server is {os} on {machine}: only Linux and macOS on x86_64 or aarch64 work")]
pub struct UnsupportedServer {
    /// What `uname -s` printed.
    pub os: String,
    /// What `uname -m` printed.
    pub machine: String,
}

/// What ssh is told to run.
#[must_use]
pub fn remote_command(dns: Option<IpAddr>) -> String {
    let arguments = dns.map_or_else(
        || SERVER_SUBCOMMAND.to_string(),
        |dns| format!("{SERVER_SUBCOMMAND} {dns}"),
    );
    format!("exec sh -c '{}'", SCRIPT.replace("ARGS", &arguments))
}

/// The system of the server, as `uname` names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerSystem {
    /// What `uname -s` printed.
    pub os: String,
    /// What `uname -m` printed.
    pub machine: String,
}

impl ServerSystem {
    /// The release of hx that runs there.
    ///
    /// # Errors
    ///
    /// Fails when no release of hx runs there.
    pub fn release_target(&self) -> Result<&'static str, UnsupportedServer> {
        match (self.os.as_str(), self.machine.as_str()) {
            ("Linux", "x86_64" | "amd64") => Ok("x86_64-unknown-linux-musl"),
            ("Linux", "aarch64" | "arm64") => Ok("aarch64-unknown-linux-musl"),
            ("Darwin", "x86_64") => Ok("x86_64-apple-darwin"),
            ("Darwin", "arm64") => Ok("aarch64-apple-darwin"),
            (os, machine) => Err(UnsupportedServer {
                os: os.to_string(),
                machine: machine.to_string(),
            }),
        }
    }
}

/// An hx binary for the server.
#[derive(Debug, Clone)]
pub struct Binary {
    /// Its directory on the server: version and hash.
    pub key: String,
    /// The program.
    pub bytes: Arc<[u8]>,
}

/// Waits for the server to name its system.
///
/// # Errors
///
/// Fails when the connection breaks or something else answers.
pub async fn read_system(
    from: &mut (impl AsyncBufRead + Unpin),
) -> Result<ServerSystem, BootstrapError> {
    let line = read_marked(from).await?;
    let words: Vec<&str> = line.split(' ').collect();
    match words[..] {
        ["system", os, machine] => Ok(ServerSystem {
            os: os.into(),
            machine: machine.into(),
        }),
        _ => Err(BootstrapError::UnexpectedAnswer(line)),
    }
}

/// Sends `binary` if the server does not have it. Afterwards the server
/// helper is at the other end.
///
/// # Errors
///
/// Fails when the connection breaks, and when the server cannot keep or run the
/// binary.
pub async fn start_server(
    from: &mut (impl AsyncBufRead + Unpin),
    to: &mut (impl AsyncWrite + Unpin),
    binary: &Binary,
) -> Result<(), BootstrapError> {
    let header = format!("{} {}\n", binary.key, binary.bytes.len());
    send_bytes(to, header.as_bytes()).await?;
    let mut answer = read_marked(from).await?;
    if answer == "need" {
        send_bytes(to, &binary.bytes).await?;
        answer = read_marked(from).await?;
    } else if answer == "have" {
        answer = read_marked(from).await?;
    }
    match answer.strip_prefix("failed ") {
        Some(problem) => Err(BootstrapError::GaveUp(problem.to_string())),
        None if answer == "run" => Ok(()),
        None => Err(BootstrapError::UnexpectedAnswer(answer)),
    }
}

async fn send_bytes(to: &mut (impl AsyncWrite + Unpin), bytes: &[u8]) -> io::Result<()> {
    to.write_all(bytes).await?;
    to.flush().await
}

async fn read_marked(from: &mut (impl AsyncBufRead + Unpin)) -> Result<String, BootstrapError> {
    let mut limited = from.take(MAX_NOISE);
    loop {
        let mut line = Vec::new();
        if limited.read_until(b'\n', &mut line).await? == 0 {
            return Err(BootstrapError::Ended);
        }
        let line = String::from_utf8_lossy(&line);
        // The noise may have no line break: docs/specs/SPEC-0002-ssh.md
        if let Some((_, answer)) = line.split_once(MARKER) {
            return Ok(answer.trim_end().to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::process::Stdio;
    use std::time::Duration;
    use tokio::io::BufReader;
    use tokio::process::{Child, Command};

    const FAKE_HX: &str =
        "#!/bin/sh\n[ \"$1\" = --version ] && exit 0\necho \"ran $*\"\nexec cat\n";

    fn binary(text: &str) -> Binary {
        Binary {
            key: "0.0.0-abc".into(),
            bytes: text.as_bytes().into(),
        }
    }

    fn login(shell: &str, home: &Path, noise: &str) -> Child {
        let command = remote_command(Some("9.9.9.9".parse().unwrap()));
        Command::new(shell)
            .arg("-c")
            .arg(format!("{noise}{command}"))
            .env("HOME", home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap()
    }

    async fn run(
        shell: &str,
        home: &Path,
        noise: &str,
        binary: &Binary,
    ) -> Result<String, BootstrapError> {
        let mut child = login(shell, home, noise);
        let mut to = child.stdin.take().unwrap();
        let mut from = BufReader::new(child.stdout.take().unwrap());
        let system = read_system(&mut from).await?;
        assert!(system.release_target().is_ok(), "{system:?}");
        start_server(&mut from, &mut to, binary).await?;
        to.write_all(b"first bytes\n").await.unwrap();
        drop(to);
        let mut rest = String::new();
        from.read_to_string(&mut rest).await.unwrap();
        Ok(rest)
    }

    const RAN: &str = "ran __shuttle-server 9.9.9.9\nfirst bytes\n";

    #[test]
    fn the_command_survives_every_login_shell() {
        let command = remote_command(None);
        let script = command.strip_prefix("exec sh -c '").unwrap();
        let script = script.strip_suffix('\'').unwrap();
        assert!(!script.contains(['\'', '\\', '!', '\n']));
        assert!(script.ends_with("exec \"$f\" __shuttle-server"));
    }

    async fn uploads_once(shell: &str) {
        let installed = Command::new(shell).arg("-c").arg("true").output().await;
        if installed.is_err() {
            return;
        }
        let home = tempfile::tempdir().unwrap();
        let binary = binary(FAKE_HX);
        let first = run(shell, home.path(), "", &binary).await;
        assert_eq!(first.unwrap(), RAN, "{shell}");
        let known = Binary {
            bytes: [].into(),
            ..binary
        };
        let second = run(shell, home.path(), "echo Welcome; echo; ", &known).await;
        assert_eq!(second.unwrap(), RAN, "{shell}");
    }

    #[tokio::test]
    async fn uploads_once_whatever_the_login_shell() {
        tokio::join!(
            uploads_once("/bin/sh"),
            uploads_once("bash"),
            uploads_once("zsh"),
            uploads_once("fish"),
            uploads_once("tcsh"),
        );
    }

    #[tokio::test]
    async fn a_truncated_upload_is_not_kept() {
        let home = tempfile::tempdir().unwrap();
        let mut child = login("/bin/sh", home.path(), "printf noise; ");
        let mut to = child.stdin.take().unwrap();
        let mut from = BufReader::new(child.stdout.take().unwrap());
        read_system(&mut from).await.unwrap();
        to.write_all(b"0.0.0-abc 5000\n#!/bin/sh\n").await.unwrap();
        drop(to);
        assert_eq!(read_marked(&mut from).await.unwrap(), "need");
        let answer = read_marked(&mut from).await.unwrap();
        assert!(answer.starts_with("failed cannot store"), "{answer}");
        let dir = home.path().join(".cache/hx/shuttle/0.0.0-abc");
        assert_eq!(std::fs::read_dir(dir).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn a_binary_that_does_not_run_is_reported() {
        let home = tempfile::tempdir().unwrap();
        let bad = binary("#!/bin/sh\nexit 3\n");
        let err = run("/bin/sh", home.path(), "", &bad).await.unwrap_err();
        assert!(err.to_string().contains("does not run"), "{err}");
    }

    #[tokio::test]
    async fn nothing_is_sent_before_the_confirmation() {
        let (hx, server) = tokio::io::duplex(1024);
        let (from, mut to) = tokio::io::split(hx);
        let starting = tokio::spawn(async move {
            let mut from = BufReader::new(from);
            start_server(&mut from, &mut to, &binary("1234")).await
        });
        let (mut from_hx, mut to_hx) = tokio::io::split(server);
        let mut buffer = vec![0; 64];
        let read = from_hx.read(&mut buffer).await.unwrap();
        assert_eq!(&buffer[..read], b"0.0.0-abc 4\n");
        to_hx.write_all(b"hx-shuttle: need\n").await.unwrap();
        let read = from_hx.read(&mut buffer).await.unwrap();
        assert_eq!(&buffer[..read], b"1234");
        let more = tokio::time::timeout(Duration::from_millis(100), from_hx.read(&mut buffer));
        assert!(more.await.is_err(), "hx sent something early");
        to_hx.write_all(b"hx-shuttle: run\n").await.unwrap();
        starting.await.unwrap().unwrap();
    }

    #[test]
    fn each_supported_system_has_a_release() {
        let target = |os: &str, machine: &str| {
            let system = ServerSystem {
                os: os.into(),
                machine: machine.into(),
            };
            system.release_target()
        };
        assert_eq!(target("Linux", "x86_64"), Ok("x86_64-unknown-linux-musl"));
        assert_eq!(target("Darwin", "arm64"), Ok("aarch64-apple-darwin"));
        assert!(target("FreeBSD", "amd64").is_err());
    }
}
