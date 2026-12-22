//! End-to-end tests of `hx shuttle`. None of them may get as far as `sudo`:
//! the command cuts the network. They run `--dry-run`, or are refused. A
//! fake `ssh` stands in front of the real one, and the leak tests in
//! `tests/net` cover the rest inside a virtual machine.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use predicates::prelude::*;
use tempfile::TempDir;

struct Hx {
    tmp: TempDir,
}

impl Hx {
    fn new() -> Self {
        let hx = Self {
            tmp: tempfile::tempdir().unwrap(),
        };
        hx.ssh("hostname 192.0.2.1\nport 2222");
        hx
    }

    /// Makes `ssh -G` print `config`, and any other use of ssh fail.
    fn ssh(&self, config: &str) {
        let script = format!("#!/bin/sh\n[ \"$1\" = -G ] || exit 9\ncat <<END\n{config}\nEND\n");
        self.tool("ssh", &script);
        self.tool("sudo", "#!/bin/sh\nexit 1\n");
    }

    fn tool(&self, name: &str, script: &str) {
        let path = self.tmp.path().join(name);
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn config(&self, text: &str) {
        let dir = self.tmp.path().join("hx");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("config.toml"), text).unwrap();
    }

    fn shuttle(&self, args: &[&str]) -> assert_cmd::Command {
        let mut path = std::ffi::OsString::from(self.tmp.path());
        path.push(":/usr/bin:/bin:/usr/sbin:/sbin");
        let mut cmd = assert_cmd::Command::cargo_bin("hx").unwrap();
        cmd.env("XDG_CONFIG_HOME", self.tmp.path())
            .env("XDG_CACHE_HOME", self.tmp.path())
            .env("PATH", path)
            .env_remove("HX_CONFIG")
            .env_remove("SSH_CONNECTION")
            .arg("shuttle")
            .args(args);
        cmd
    }
}

/// `--dry-run` asks the system for its addresses and routes.
fn has_network_tools() -> bool {
    cfg!(target_os = "macos") || hx_shuttle_root::system::find_tool("ip").is_some()
}

#[test]
fn dry_run_prints_the_whole_change() {
    if !has_network_tools() {
        return;
    }
    let output = Hx::new()
        .shuttle(&["me@vps", "--dry-run"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr.contains("Network is unreachable") {
        return; // This machine is offline.
    }
    assert!(output.status.success(), "{stderr}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    for part in [
        "# Packet filter",
        "192.0.2.1",
        "2222",
        "0.0.0.0/1",
        "::/1",
        "# DNS",
        "198.18.",
    ] {
        assert!(stdout.contains(part), "{part} is missing in:\n{stdout}");
    }
}

#[test]
fn a_host_is_needed() {
    Hx::new()
        .shuttle(&["--dry-run"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("pass the SSH server"));
}

#[test]
fn invalid_values_are_usage_errors() {
    for args in [
        &["-oProxyCommand=x"][..],
        &["vps:0"],
        &["[2001:db8::1]:22"],
        &["vps", "--exclude", "8.8.8.0/24"],
        &["vps", "--dead-after", "1s"],
        &["vps", "--dns", "one.one.one.one"],
        &["vps", "--unlock"],
    ] {
        Hx::new().shuttle(args).assert().code(2);
    }
}

#[test]
fn a_jump_host_is_a_usage_error() {
    if !has_network_tools() {
        return;
    }
    let hx = Hx::new();
    hx.ssh("hostname vps\nport 22\nproxyjump bastion");
    hx.shuttle(&["vps", "--dry-run"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("ProxyJump"));
}

#[test]
fn port_53_is_a_usage_error() {
    if !has_network_tools() {
        return;
    }
    let hx = Hx::new();
    hx.ssh("hostname 192.0.2.1\nport 53");
    let assert = hx.shuttle(&["vps", "--dry-run"]).assert();
    let stderr = String::from_utf8_lossy(&assert.get_output().stderr).into_owned();
    if !stderr.contains("Network is unreachable") {
        assert.code(2).stderr(predicate::str::contains("port 53"));
    }
}

#[test]
fn an_ssh_session_is_not_cut() {
    if !has_network_tools() {
        return;
    }
    Hx::new()
        .shuttle(&["vps"])
        .env("SSH_CONNECTION", "198.51.100.7 50000 192.0.2.9 22")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("SSH session from 198.51.100.7"))
        .stderr(predicate::str::contains(
            "\n    ssh -N -D 127.0.0.1:1080 vps\n",
        ))
        .stderr(predicate::str::contains("\n    hx shuttle vps\n"));
}

#[test]
fn the_config_is_used_and_checked() {
    if !has_network_tools() {
        return;
    }
    let hx = Hx::new();
    hx.config("[shuttle]\nrestore = true\n");
    hx.shuttle(&["vps", "--dry-run"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("unknown field `restore`"));
    hx.config("[shuttle]\nhost = \"bad host\"\n");
    hx.shuttle(&["--dry-run"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("in the config file"));
}

#[test]
fn hidden_subcommands_stay_hidden_and_refuse_people() {
    let hx = Hx::new();
    assert_cmd::Command::cargo_bin("hx")
        .unwrap()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("__shuttle").not());
    assert_cmd::Command::cargo_bin("hx")
        .unwrap()
        .args(["completion", "zsh"])
        .assert()
        .success()
        .stdout(predicate::str::contains("__shuttle-").not());
    if !runs_as_root() {
        assert_cmd::Command::cargo_bin("hx")
            .unwrap()
            .args(["__shuttle-root", "--unlock"])
            .env("XDG_CONFIG_HOME", hx.tmp.path())
            .assert()
            .code(1)
            .stderr(predicate::str::contains("started by hx shuttle"));
    }
}

/// The owner of a new file is the user the tests run as.
fn runs_as_root() -> bool {
    use std::os::unix::fs::MetadataExt;
    let tmp = tempfile::tempdir().unwrap();
    fs::metadata(tmp.path()).unwrap().uid() == 0
}
