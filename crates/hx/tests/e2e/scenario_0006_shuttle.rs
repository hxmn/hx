//! End-to-end tests of `hx shuttle`. None of them may get as far as `sudo`:
//! the command cuts the network. They run `--dry-run`, or are refused. A
//! fake `ssh` stands in front of the real one, and the leak tests in
//! `tests/net` cover the rest inside a virtual machine.

use anyhow::Result;
use std::fs;
use std::os::unix::fs::PermissionsExt;

use predicates::prelude::*;
use tempfile::TempDir;

struct Hx {
    temp_dir: TempDir,
}

impl Hx {
    fn new() -> Result<Self> {
        let hx = Self {
            temp_dir: tempfile::tempdir()?,
        };
        hx.write_ssh("hostname 192.0.2.1\nport 2222")?;
        Ok(hx)
    }

    fn write_ssh(&self, config: &str) -> Result<()> {
        let script = format!("#!/bin/sh\n[ \"$1\" = -G ] || exit 9\ncat <<END\n{config}\nEND\n");
        self.tool("ssh", &script)?;
        self.tool("sudo", "#!/bin/sh\nexit 1\n")?;
        Ok(())
    }

    fn tool(&self, name: &str, script: &str) -> Result<()> {
        let path = self.temp_dir.path().join(name);
        fs::write(&path, script)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
        Ok(())
    }

    fn config(&self, text: &str) -> Result<()> {
        let dir = self.temp_dir.path().join("hx");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("config.toml"), text)?;
        Ok(())
    }

    fn shuttle(&self, args: &[&str]) -> Result<assert_cmd::Command> {
        let mut path = std::ffi::OsString::from(self.temp_dir.path());
        path.push(":/usr/bin:/bin:/usr/sbin:/sbin");
        let mut command = assert_cmd::Command::cargo_bin("hx")?;
        command
            .env("XDG_CONFIG_HOME", self.temp_dir.path())
            .env("XDG_CACHE_HOME", self.temp_dir.path())
            .env("PATH", path)
            .env_remove("HX_CONFIG")
            .env_remove("SSH_CONNECTION")
            .arg("shuttle")
            .args(args);
        Ok(command)
    }
}

fn has_network_tools() -> bool {
    cfg!(target_os = "macos") || hx_shuttle_root::system::find_tool("ip").is_some()
}

#[test]
fn dry_run_prints_the_whole_change() {
    if !has_network_tools() {
        return;
    }
    let output = Hx::new()
        .unwrap()
        .shuttle(&["me@vps", "--dry-run"])
        .unwrap()
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr.contains("Network is unreachable") {
        return;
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
        .unwrap()
        .shuttle(&["--dry-run"])
        .unwrap()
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
        Hx::new().unwrap().shuttle(args).unwrap().assert().code(2);
    }
}

#[test]
fn a_jump_host_is_a_usage_error() {
    if !has_network_tools() {
        return;
    }
    let hx = Hx::new().unwrap();
    hx.write_ssh("hostname vps\nport 22\nproxyjump bastion")
        .unwrap();
    hx.shuttle(&["vps", "--dry-run"])
        .unwrap()
        .assert()
        .code(2)
        .stderr(predicate::str::contains("ProxyJump"));
}

#[test]
fn port_53_is_a_usage_error() {
    if !has_network_tools() {
        return;
    }
    let hx = Hx::new().unwrap();
    hx.write_ssh("hostname 192.0.2.1\nport 53").unwrap();
    let assert = hx.shuttle(&["vps", "--dry-run"]).unwrap().assert();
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
        .unwrap()
        .shuttle(&["vps"])
        .unwrap()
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
    let hx = Hx::new().unwrap();
    hx.config("[shuttle]\nrestore = true\n").unwrap();
    hx.shuttle(&["vps", "--dry-run"])
        .unwrap()
        .assert()
        .code(1)
        .stderr(predicate::str::contains("unknown field `restore`"));
    hx.config("[shuttle]\nhost = \"bad host\"\n").unwrap();
    hx.shuttle(&["--dry-run"])
        .unwrap()
        .assert()
        .code(1)
        .stderr(predicate::str::contains("in the config file"));
}

#[test]
fn hidden_subcommands_stay_hidden_and_refuse_people() {
    let hx = Hx::new().unwrap();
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
    if !runs_as_root().unwrap() {
        assert_cmd::Command::cargo_bin("hx")
            .unwrap()
            .args(["__shuttle-root", "--unlock"])
            .env("XDG_CONFIG_HOME", hx.temp_dir.path())
            .assert()
            .code(1)
            .stderr(predicate::str::contains("started by hx shuttle"));
    }
}

fn runs_as_root() -> Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let tmp = tempfile::tempdir()?;
    Ok(fs::metadata(tmp.path())?.uid() == 0)
}
