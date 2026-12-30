use std::time::Duration;

use hx_disk_info::inspect::TestResults;
use hx_disk_info::smart::{Attribute, AttributeFailure, SelfTestEntry, Smart};
use hx_disk_info::testing::self_test::Outcome;
use hx_disk_info::testing::speed::{Latency, Speed};
use hx_disk_info::{Drive, Filesystem, RaidRole, Space, TestLevel, assess};
use serde_json::{Value, json};

use super::*;

fn info() -> DiskInfo {
    let mut drive = Drive {
        id: "sda".into(),
        path: "/dev/sda".into(),
        model: Some("short name".into()),
        ..Drive::default()
    };
    drive.set_smart(Smart {
        passed: Some(true),
        model: Some("full name".into()),
        rotation_rpm: Some(7200),
        attributes: vec![Attribute {
            id: 197,
            name: "Current_Pending_Sector".into(),
            value: 100,
            worst: 100,
            threshold: 0,
            raw: 8,
            raw_text: "8".into(),
            failed: AttributeFailure::Never,
        }],
        self_tests: vec![SelfTestEntry {
            kind: "Short offline".into(),
            is_extended: false,
            status: "Aborted by host".into(),
            passed: None,
            hours: Some(9),
            failed_block: None,
        }],
        ..Smart::default()
    });
    DiskInfo {
        selected: "sda".into(),
        layers: vec![Layer {
            id: "sda".into(),
            name: "sda".into(),
            path: "/dev/sda".into(),
            filesystem: Some(Filesystem {
                kind: "ext4".into(),
                ..Filesystem::default()
            }),
            mounts: vec![Mount {
                path: "/".into(),
                options: "rw".into(),
                space: Some(Space {
                    total: 10,
                    used: 6,
                    available: 4,
                }),
            }],
            ..Layer::default()
        }],
        drives: vec![drive],
    }
}

fn report(inspection: &Inspection) -> Value {
    let info = info();
    let findings = assess(&info, inspection);
    let report = Report::new(&info, inspection, &findings, vec!["a note".into()]);
    serde_json::to_value(report).unwrap()
}

#[test]
fn a_disk_is_reported_with_plain_numbers() {
    let report = report(&Inspection::default());
    assert_eq!(report["schema_version"], 1);
    assert_eq!(report["verdict"], "attention");
    assert_eq!(report["findings"][0]["subject"], "sda");
    assert_eq!(report["layers"][0]["kind"], "drive");
    assert_eq!(report["layers"][0]["filesystem"]["type"], "ext4");
    assert_eq!(report["layers"][0]["mounts"][0]["available"], 4);
    assert_eq!(report["tests"], Value::Null);
    assert_eq!(report["notes"], json!(["a note"]));

    let drive = &report["drives"][0];
    assert_eq!(drive["medium"], "hdd");
    assert_eq!(drive["virtual"], false);
    assert_eq!(drive["raid"], Value::Null);
    assert_eq!(drive["model"], "full name");
    assert_eq!(drive["health"]["passed"], true);
    assert_eq!(drive["health"]["attributes"][0]["verdict"], "attention");
    assert_eq!(drive["health"]["self_tests"][0]["result"], "not_run");
}

#[test]
fn a_drive_behind_a_controller_says_so() {
    let mut info = info();
    info.drives[0].raid = Some(RaidRole::Array(0));
    info.drives.push(Drive {
        raid: Some(RaidRole::Physical(0)),
        ..Drive::default()
    });
    let report = Report::new(&info, &Inspection::default(), &[], vec![]);
    let report = serde_json::to_value(report).unwrap();
    let raid = |index: usize| &report["drives"][index]["raid"];
    assert_eq!(raid(0), &json!({"role": "array", "controller": 0}));
    assert_eq!(raid(1), &json!({"role": "physical", "controller": 0}));
}

#[test]
fn tests_say_how_they_ended_and_why() {
    let report = report(&Inspection {
        smart: vec![("sda".into(), Err("no answer".into()))],
        tests: Some(TestResults {
            level: TestLevel::Full,
            speed: Ok(Speed {
                places: vec![Some(200), None],
                average: 200,
                latency: Some(Latency {
                    median: Duration::from_micros(80),
                    slowest: Duration::from_micros(210),
                    rate: 12_000,
                }),
                failed_reads: 1,
            }),
            self_tests: vec![("sda".into(), Outcome::NotRun("no log".into()))],
            surface: Some(Err("cannot open the device".into())),
            stuck_at: Some(4096),
        }),
        ..Inspection::default()
    });
    assert_eq!(report["drives"][0]["health_error"], "no answer");
    let tests = &report["tests"];
    assert_eq!(tests["level"], "full");
    assert_eq!(tests["speed"]["result"], "failed");
    assert_eq!(tests["speed"]["places"], json!([200, null]));
    assert_eq!(tests["speed"]["latency_p99_micros"], 210);
    assert_eq!(
        tests["self_tests"],
        json!([{"drive": "sda", "result": "not_run", "reason": "no log"}])
    );
    assert_eq!(tests["surface"]["result"], "not_run");
    assert_eq!(tests["surface"]["reason"], "cannot open the device");
    assert_eq!(tests["stuck_at"], 4096);
}
