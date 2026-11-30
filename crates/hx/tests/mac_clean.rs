//! End-to-end tests of `hx mac-clean`. Every run works on a home directory
//! built inside a fresh temporary directory, named with `--home`, and never
//! on the real one: the command deletes permanently.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use predicates::prelude::*;
use tempfile::TempDir;

const MIB: usize = 1 << 20;

/// Runs hx with an empty config home so the developer's own config never
/// leaks into a test.
struct Hx {
    config_home: TempDir,
}

impl Hx {
    fn new() -> Self {
        Self {
            config_home: tempfile::tempdir().unwrap(),
        }
    }

    fn cmd(&self) -> assert_cmd::Command {
        let mut cmd = assert_cmd::Command::cargo_bin("hx").unwrap();
        cmd.env("XDG_CONFIG_HOME", self.config_home.path())
            .env_remove("HX_CONFIG");
        cmd
    }

    /// `hx mac-clean --home <home> --apps <apps> <args>`
    fn mac_clean(&self, fixture: &Fixture, args: &[&str]) -> assert_cmd::Command {
        let mut cmd = self.cmd();
        cmd.arg("mac-clean")
            .arg("--home")
            .arg(fixture.home())
            .arg("--apps")
            .arg(fixture.apps())
            .args(args);
        cmd
    }
}

/// A temporary directory holding `home` and `apps`.
struct Fixture {
    tmp: TempDir,
}

impl Fixture {
    fn home(&self) -> PathBuf {
        self.tmp.path().join("home")
    }

    fn apps(&self) -> PathBuf {
        self.tmp.path().join("apps")
    }

    fn library(&self) -> PathBuf {
        self.home().join("Library")
    }
}

fn write(path: &Path, bytes: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![7u8; bytes]).unwrap();
}

/// Sets the modification time of `path` and of everything below it to `days`
/// days ago. Call it after the tree is complete: creating an entry in a
/// directory makes that directory look modified again.
fn age_tree(path: &Path, days: u64) {
    if path.is_dir() {
        for entry in fs::read_dir(path).unwrap() {
            age_tree(&entry.unwrap().path(), days);
        }
    }
    let time = SystemTime::now() - Duration::from_secs(days * 86_400);
    fs::File::open(path).unwrap().set_modified(time).unwrap();
}

fn write_app(apps: &Path, name: &str, id: &str) {
    let info = apps.join(name).join("Contents/Info.plist");
    fs::create_dir_all(info.parent().unwrap()).unwrap();
    let text = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <plist version=\"1.0\">\n<dict>\n\
         \t<key>CFBundleIdentifier</key>\n\t<string>{id}</string>\n\
         </dict>\n</plist>\n"
    );
    fs::write(info, text).unwrap();
}

/// What `hx mac-clean` lists in the fixture with default flags, relative to
/// the home directory.
const LISTED: [&str; 7] = [
    "Library/Preferences/com.gone.editor.plist",
    "Library/Saved Application State/com.gone.editor.savedState",
    "Library/Application Support/com.gone.editor",
    "Library/Caches/com.kept.player",
    "Library/Logs/OldApp",
    "Library/Developer/Xcode/DerivedData/Proj-abc",
    "Downloads/Editor-1.0.dmg",
];

/// What must stay whatever the flags.
const KEPT: [&str; 5] = [
    "Library/Preferences/com.kept.player.plist",
    "Library/Application Support/com.kept.player/library.db",
    "Library/Application Support/io.tool.cli/config.toml",
    "Library/Caches/com.apple.Safari/blob",
    "Downloads/notes.txt",
];

/// One uninstalled app (`com.gone.editor`), one installed app
/// (`com.kept.player`), a tool without an app (`io.tool.cli`), and stale
/// files of every kind, all 400 days old. One cache is fresh and one is
/// small.
fn fixture() -> Fixture {
    let fixture = Fixture {
        tmp: tempfile::tempdir().unwrap(),
    };
    let home = fixture.home();
    let lib = fixture.library();
    write(&lib.join("Preferences/com.gone.editor.plist"), 100);
    write(&lib.join("Preferences/com.kept.player.plist"), 100);
    write(
        &lib.join("Saved Application State/com.gone.editor.savedState/windows.plist"),
        100,
    );
    write(
        &lib.join("Application Support/com.gone.editor/data.db"),
        64 * 1024,
    );
    write(
        &lib.join("Application Support/com.kept.player/library.db"),
        100,
    );
    write(
        &lib.join("Application Support/io.tool.cli/config.toml"),
        100,
    );
    write(&lib.join("Caches/com.kept.player/blob"), 2 * MIB);
    write(&lib.join("Caches/com.apple.Safari/blob"), 2 * MIB);
    write(&lib.join("Caches/tiny/blob"), 100);
    write(&lib.join("Logs/OldApp/app.log"), 2 * MIB);
    write(
        &lib.join("Developer/Xcode/DerivedData/Proj-abc/build.o"),
        3 * MIB,
    );
    write(&home.join("Downloads/Editor-1.0.dmg"), 2 * MIB);
    write(&home.join("Downloads/notes.txt"), 2 * MIB);
    age_tree(&home, 400);
    // Created after the ageing, so it is fresh.
    write(&lib.join("Caches/fresh-tool/blob"), 2 * MIB);

    write_app(&fixture.apps(), "Player.app", "com.kept.player");
    fixture
}

fn stdout_of(cmd: &mut assert_cmd::Command) -> String {
    let output = cmd.assert().success().get_output().stdout.clone();
    String::from_utf8(output).unwrap()
}

fn assert_all_in_place(fixture: &Fixture) {
    for path in LISTED.iter().chain(&KEPT) {
        assert!(fixture.home().join(path).exists(), "{path} is gone");
    }
}

#[test]
fn dry_run_lists_items_and_deletes_nothing() {
    let hx = Hx::new();
    let fixture = fixture();
    let out = stdout_of(&mut hx.mac_clean(&fixture, &["--dry-run"]));
    for path in LISTED {
        assert!(out.contains(path), "missing {path:?} in:\n{out}");
    }
    for expected in [
        "SIZE",
        "leftover",
        "cache",
        "log",
        "xcode",
        "installer",
        "Found 7 items",
        "Dry run: nothing deleted.",
    ] {
        assert!(out.contains(expected), "missing {expected:?} in:\n{out}");
    }
    for absent in [
        "io.tool.cli",
        "fresh-tool",
        "tiny",
        "com.apple",
        "notes.txt",
    ] {
        assert!(!out.contains(absent), "unexpected {absent:?} in:\n{out}");
    }
    assert_all_in_place(&fixture);
}

#[test]
fn yes_deletes_listed_items_and_nothing_else() {
    let hx = Hx::new();
    let fixture = fixture();
    let assert = hx.mac_clean(&fixture, &["--yes"]).assert().success();
    let output = assert.get_output();
    let out = String::from_utf8_lossy(&output.stdout);
    assert!(out.contains("Deleted 7 items"), "{out}");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");

    for path in LISTED {
        assert!(!fixture.home().join(path).exists(), "{path} still exists");
    }
    for path in KEPT {
        assert!(fixture.home().join(path).exists(), "{path} is gone");
    }
    assert!(fixture.library().join("Caches/fresh-tool/blob").exists());
    assert!(fixture.library().join("Caches/tiny/blob").exists());
    // The directories the items were in stay, and nothing is put aside.
    for dir in [
        "Library/Preferences",
        "Library/Saved Application State",
        "Library/Application Support",
        "Library/Caches",
        "Library/Logs",
        "Library/Developer/Xcode/DerivedData",
        "Downloads",
    ] {
        assert!(fixture.home().join(dir).is_dir(), "{dir} is gone");
    }
    assert!(!fixture.home().join(".Trash").exists());
}

#[test]
fn kind_limits_the_listing() {
    let hx = Hx::new();
    let fixture = fixture();
    let out = stdout_of(&mut hx.mac_clean(&fixture, &["--kind", "log,installer", "--dry-run"]));
    assert!(out.contains("Found 2 items"), "{out}");
    assert!(out.contains("OldApp"), "{out}");
    assert!(out.contains("Editor-1.0.dmg"), "{out}");

    let out = stdout_of(&mut hx.mac_clean(
        &fixture,
        &["--kind", "leftover", "--kind", "xcode", "--dry-run"],
    ));
    assert!(out.contains("Found 4 items"), "{out}");
    assert!(!out.contains("OldApp"), "{out}");
}

#[test]
fn unknown_kind_is_usage_error() {
    let hx = Hx::new();
    let fixture = fixture();
    hx.mac_clean(&fixture, &["--kind", "caches", "--dry-run"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("unknown kind \"caches\""));
}

#[test]
fn older_than_and_min_size_widen_the_listing() {
    let hx = Hx::new();
    let fixture = fixture();
    let out = stdout_of(&mut hx.mac_clean(
        &fixture,
        &["--older-than", "0d", "--min-size", "0", "--dry-run"],
    ));
    assert!(out.contains("Found 9 items"), "{out}");
    assert!(out.contains("fresh-tool"), "{out}");
    assert!(out.contains("tiny"), "{out}");

    let out = stdout_of(&mut hx.mac_clean(&fixture, &["--min-size", "3M", "--dry-run"]));
    // The three leftovers, whatever their size, and the 3 MiB Xcode item.
    assert!(out.contains("Found 4 items"), "{out}");
}

#[test]
fn invalid_size_and_age_are_usage_errors() {
    let hx = Hx::new();
    let fixture = fixture();
    hx.mac_clean(&fixture, &["--min-size", "1k", "--dry-run"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("invalid size"));
    hx.mac_clean(&fixture, &["--older-than", "6x", "--dry-run"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("invalid age"));
}

#[test]
fn without_terminal_requires_a_mode_flag() {
    let hx = Hx::new();
    let fixture = fixture();
    hx.mac_clean(&fixture, &[])
        .assert()
        .code(2)
        .stderr(predicate::str::contains(
            "not running in a terminal: pass --dry-run to list or --yes to delete without asking",
        ));
    assert_all_in_place(&fixture);
}

#[test]
fn dry_run_conflicts_with_yes() {
    let hx = Hx::new();
    let fixture = fixture();
    hx.mac_clean(&fixture, &["--dry-run", "--yes"])
        .assert()
        .code(2);
    assert_all_in_place(&fixture);
}

#[test]
fn home_requires_apps() {
    let hx = Hx::new();
    let fixture = fixture();
    hx.cmd()
        .arg("mac-clean")
        .arg("--home")
        .arg(fixture.home())
        .arg("--dry-run")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("--apps"));
}

// On macOS this would scan the real home directory.
#[cfg(not(target_os = "macos"))]
#[test]
fn other_systems_need_the_home_flag() {
    let hx = Hx::new();
    hx.cmd()
        .args(["mac-clean", "--dry-run"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains(
            "pass --home <DIR> and --apps <DIR>",
        ));
}

#[test]
fn missing_home_fails() {
    let hx = Hx::new();
    let fixture = fixture();
    hx.cmd()
        .arg("mac-clean")
        .arg("--home")
        .arg(fixture.tmp.path().join("missing"))
        .arg("--apps")
        .arg(fixture.apps())
        .arg("--dry-run")
        .assert()
        .code(1)
        .stderr(predicate::str::contains("cannot scan"));
}

#[test]
fn home_without_library_fails() {
    let hx = Hx::new();
    let fixture = fixture();
    hx.cmd()
        .arg("mac-clean")
        .arg("--home")
        .arg(fixture.apps())
        .arg("--apps")
        .arg(fixture.apps())
        .arg("--dry-run")
        .assert()
        .code(1)
        .stderr(predicate::str::contains("it has no Library directory"));
}

#[test]
fn missing_apps_directory_fails() {
    let hx = Hx::new();
    let fixture = fixture();
    hx.cmd()
        .arg("mac-clean")
        .arg("--home")
        .arg(fixture.home())
        .arg("--apps")
        .arg(fixture.tmp.path().join("missing"))
        .arg("--yes")
        .assert()
        .code(1)
        .stderr(predicate::str::contains("cannot read app directory"));
    assert_all_in_place(&fixture);
}

#[test]
fn without_installed_apps_leftovers_are_not_searched() {
    let hx = Hx::new();
    let fixture = fixture();
    let empty = fixture.tmp.path().join("no-apps");
    fs::create_dir(&empty).unwrap();
    let assert = hx
        .cmd()
        .arg("mac-clean")
        .arg("--home")
        .arg(fixture.home())
        .arg("--apps")
        .arg(&empty)
        .arg("--dry-run")
        .assert()
        .success();
    let output = assert.get_output();
    let out = String::from_utf8_lossy(&output.stdout);
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(out.contains("Found 4 items"), "{out}");
    assert!(!out.contains("leftover"), "{out}");
    assert!(err.contains("warning: no apps found in"), "{err}");
    assert!(
        err.contains("leftovers of uninstalled apps were not searched"),
        "{err}"
    );
}

#[test]
fn recent_activity_holds_back_leftovers() {
    let hx = Hx::new();
    let fixture = fixture();
    // Something else of the vendor `com.gone` was written just now.
    write(&fixture.library().join("Caches/com.gone.helper/blob"), 100);
    let assert = hx.mac_clean(&fixture, &["--dry-run"]).assert().success();
    let output = assert.get_output();
    let out = String::from_utf8_lossy(&output.stdout);
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(out.contains("Found 4 items"), "{out}");
    assert!(!out.contains("leftover"), "{out}");
    assert!(
        err.contains(
            "note: held back 3 leftovers: files of the same vendor changed in the last 30 days"
        ),
        "{err}"
    );
}

#[test]
fn empty_home_reports_nothing_to_clean() {
    let hx = Hx::new();
    let fixture = Fixture {
        tmp: tempfile::tempdir().unwrap(),
    };
    fs::create_dir_all(fixture.library()).unwrap();
    write_app(&fixture.apps(), "Player.app", "com.kept.player");
    hx.mac_clean(&fixture, &["--dry-run"])
        .assert()
        .success()
        .stdout("Nothing to clean.\n")
        .stderr("");
    hx.mac_clean(&fixture, &["--yes"])
        .assert()
        .success()
        .stdout("Nothing to clean.\n");
}

#[test]
fn config_disables_kinds_and_ignores_names() {
    let hx = Hx::new();
    let fixture = fixture();
    let config = fixture.tmp.path().join("config.toml");
    fs::write(
        &config,
        "[mac-clean]\ndisable = [\"installer\"]\nignore = [\"com.gone.editor\", \"oldapp\"]\n",
    )
    .unwrap();
    let out = stdout_of(
        hx.mac_clean(&fixture, &["--dry-run"])
            .env("HX_CONFIG", &config),
    );
    assert!(out.contains("Found 2 items"), "{out}");
    assert!(out.contains("com.kept.player"), "{out}");
    assert!(out.contains("Proj-abc"), "{out}");

    // Naming a kind searches it even though the config turns it off.
    let out = stdout_of(
        hx.mac_clean(&fixture, &["--kind", "installer", "--dry-run"])
            .env("HX_CONFIG", &config),
    );
    assert!(out.contains("Found 1 item "), "{out}");
    assert!(out.contains("Editor-1.0.dmg"), "{out}");
}

#[test]
fn invalid_config_fails() {
    let hx = Hx::new();
    let fixture = fixture();
    let config = fixture.tmp.path().join("config.toml");
    fs::write(&config, "[mac-clean]\ndisable = [\"caches\"]\n").unwrap();
    hx.mac_clean(&fixture, &["--yes"])
        .env("HX_CONFIG", &config)
        .assert()
        .code(1)
        .stderr(predicate::str::contains("unknown kind \"caches\""));
    assert_all_in_place(&fixture);

    fs::write(&config, "[mac-clean]\ncolour = true\n").unwrap();
    hx.mac_clean(&fixture, &["--dry-run"])
        .env("HX_CONFIG", &config)
        .assert()
        .code(1)
        .stderr(predicate::str::contains("invalid config file"));
}

#[test]
fn mac_clean_agents_help_prints_only_its_section() {
    let hx = Hx::new();
    hx.cmd()
        .args(["mac-clean", "--agents-help"])
        .assert()
        .success()
        .stdout(predicate::str::starts_with("## hx mac-clean"));
    hx.cmd().arg("--agents-help").assert().success().stdout(
        predicate::str::contains("## hx clean").and(predicate::str::contains("## hx mac-clean")),
    );
}

fn json_of(cmd: &mut assert_cmd::Command) -> serde_json::Value {
    let assert = cmd.assert().success().stderr("");
    serde_json::from_slice(&assert.get_output().stdout).unwrap()
}

#[test]
fn json_dry_run_report() {
    let hx = Hx::new();
    let fixture = fixture();
    let report = json_of(&mut hx.mac_clean(&fixture, &["--dry-run", "--json"]));
    assert_eq!(report["schema_version"], 1);
    assert_eq!(report["dry_run"], true);
    assert_eq!(report["apps_found"], 1);
    assert_eq!(report["leftovers_searched"], true);
    let home = fs::canonicalize(fixture.home()).unwrap();
    assert_eq!(report["home"], home.to_string_lossy().as_ref());

    let items = report["items"].as_array().unwrap();
    assert_eq!(items.len(), 7);
    assert!(items.iter().all(|item| item["status"] == "would_delete"));
    // The largest comes first.
    let first = items[0]["path"].as_str().unwrap();
    assert!(first.ends_with("DerivedData/Proj-abc"), "{first}");
    let mut kinds: Vec<&str> = items
        .iter()
        .map(|item| item["kind"].as_str().unwrap())
        .collect();
    kinds.sort();
    assert_eq!(
        kinds,
        [
            "cache",
            "installer",
            "leftover",
            "leftover",
            "leftover",
            "log",
            "xcode"
        ]
    );
    for item in items {
        let expected = if item["kind"] == "leftover" {
            serde_json::json!("com.gone.editor")
        } else {
            serde_json::Value::Null
        };
        assert_eq!(item["bundle_id"], expected, "{item}");
        assert!(item["age_days"].as_u64().unwrap() >= 399, "{item}");
    }
    assert_eq!(report["summary"]["found"], 7);
    assert_eq!(report["summary"]["deleted"], 0);
    assert_all_in_place(&fixture);
}

#[test]
fn json_yes_report() {
    let hx = Hx::new();
    let fixture = fixture();
    let report = json_of(&mut hx.mac_clean(&fixture, &["--yes", "--json"]));
    assert_eq!(report["dry_run"], false);
    let items = report["items"].as_array().unwrap();
    assert_eq!(items.len(), 7);
    assert!(items.iter().all(|item| item["status"] == "deleted"));
    for item in items {
        assert!(
            !Path::new(item["path"].as_str().unwrap()).exists(),
            "{item}"
        );
    }
    assert_eq!(report["summary"]["deleted"], 7);
    assert_eq!(report["summary"]["failed"], 0);
    for path in KEPT {
        assert!(fixture.home().join(path).exists(), "{path} is gone");
    }
}

#[test]
fn json_report_carries_what_the_notes_say() {
    let hx = Hx::new();
    let fixture = fixture();
    write(&fixture.library().join("Caches/com.gone.helper/blob"), 100);
    let report =
        json_of(&mut hx.mac_clean(&fixture, &["--kind", "leftover,log", "--dry-run", "--json"]));
    assert_eq!(report["kinds"], serde_json::json!(["leftover", "log"]));
    assert_eq!(report["summary"]["fresh_leftovers"], 3);
    assert_eq!(report["summary"]["found"], 1);

    let empty = fixture.tmp.path().join("no-apps");
    fs::create_dir(&empty).unwrap();
    let mut cmd = hx.cmd();
    cmd.arg("mac-clean")
        .arg("--home")
        .arg(fixture.home())
        .arg("--apps")
        .arg(&empty)
        .args(["--dry-run", "--json"]);
    let report = json_of(&mut cmd);
    assert_eq!(report["apps_found"], 0);
    assert_eq!(report["leftovers_searched"], false);
}

#[test]
fn json_empty_home_report() {
    let hx = Hx::new();
    let fixture = Fixture {
        tmp: tempfile::tempdir().unwrap(),
    };
    fs::create_dir_all(fixture.library()).unwrap();
    write_app(&fixture.apps(), "Player.app", "com.kept.player");
    let report = json_of(&mut hx.mac_clean(&fixture, &["--yes", "--json"]));
    assert_eq!(report["items"], serde_json::json!([]));
    assert_eq!(report["summary"]["found"], 0);
}

#[test]
fn json_requires_mode_flag() {
    let hx = Hx::new();
    let fixture = fixture();
    hx.mac_clean(&fixture, &["--json"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains(
            "--json requires --dry-run or --yes",
        ));
    assert_all_in_place(&fixture);
}

/// Makes `dir` read-only so its entries cannot be removed, runs `f`, then
/// restores the permissions so the temp dir can be cleaned up. Returns false
/// when permissions are not enforced (running as root).
#[cfg(unix)]
fn with_read_only(dir: &Path, f: impl FnOnce()) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o555)).unwrap();
    let enforced = fs::write(dir.join("probe"), b"").is_err();
    if enforced {
        f();
    }
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).unwrap();
    enforced
}

#[cfg(unix)]
#[test]
fn failed_deletion_is_reported_and_exits_1() {
    let hx = Hx::new();
    let fixture = fixture();
    // A read-only item: the file inside it cannot be removed.
    let old_app = fixture.library().join("Logs/OldApp");
    let ran = with_read_only(&old_app, || {
        let assert = hx.mac_clean(&fixture, &["--yes"]).assert().code(1);
        let output = assert.get_output();
        let out = String::from_utf8_lossy(&output.stdout);
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(out.contains("Deleted 6 items"), "{out}");
        assert!(out.contains("; 1 failed."), "{out}");
        assert!(err.contains("error: cannot delete"), "{err}");
        assert!(err.contains("OldApp"), "{err}");
        // The reason is printed once.
        assert_eq!(err.matches("(os error").count(), 1, "{err}");
    });
    if !ran {
        eprintln!("permissions not enforced; skipping");
        return;
    }
    assert!(old_app.join("app.log").exists());
    assert!(
        !fixture
            .library()
            .join("Preferences/com.gone.editor.plist")
            .exists()
    );
}

#[cfg(unix)]
#[test]
fn failed_deletion_in_json_report() {
    let hx = Hx::new();
    let fixture = fixture();
    let old_app = fixture.library().join("Logs/OldApp");
    with_read_only(&old_app, || {
        let assert = hx
            .mac_clean(&fixture, &["--yes", "--json"])
            .assert()
            .code(1)
            .stderr("");
        let report: serde_json::Value =
            serde_json::from_slice(&assert.get_output().stdout).unwrap();
        assert_eq!(report["summary"]["failed"], 1);
        assert_eq!(report["summary"]["deleted"], 6);
        let failed = report["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["status"] == "failed")
            .expect("no failed entry");
        assert_eq!(failed["kind"], "log");
        assert!(failed["error"].is_string(), "{failed}");
    });
}
