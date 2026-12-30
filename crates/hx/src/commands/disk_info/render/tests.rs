use std::time::Duration;

use hx_disk_info::inspect::TestResults;
use hx_disk_info::smart::{Attribute, AttributeFailure, SelfTestEntry, Smart};
use hx_disk_info::testing::self_test::Outcome;
use hx_disk_info::testing::speed::{Latency, Speed};
use hx_disk_info::testing::surface::Surface;
use hx_disk_info::volume::LogicalVolume;
use hx_disk_info::{Filesystem, Mount, RaidRole, Space, TestLevel, assess};

use super::*;

const GIB: u64 = 1 << 30;

fn layer(name: &str, kind: LayerKind, parents: &[&str]) -> Layer {
    Layer {
        id: name.to_string(),
        name: name.to_string(),
        path: format!("/dev/{name}").into(),
        kind,
        size: Some(100 * GIB),
        parents: parents.iter().map(ToString::to_string).collect(),
        ..Layer::default()
    }
}

fn ssd() -> DiskInfo {
    let mut root = layer("my--vg-root", LayerKind::Lvm, &["nvme0n1p3"]);
    root.filesystem = Some(Filesystem {
        kind: "ext4".into(),
        ..Filesystem::default()
    });
    root.mounts = vec![Mount {
        path: "/".into(),
        options: "rw".into(),
        space: Some(Space {
            total: 100 * GIB,
            used: 60 * GIB,
            available: 40 * GIB,
        }),
    }];
    DiskInfo {
        selected: "my--vg-root".into(),
        layers: vec![
            layer("nvme0n1", LayerKind::Drive, &[]),
            layer("nvme0n1p3", LayerKind::Partition, &["nvme0n1"]),
            root,
        ],
        drives: vec![Drive {
            id: "nvme0n1".into(),
            size: Some(1_000_204_886_016),
            medium: Some(Medium::Ssd),
            model: Some("Samsung SSD 990 PRO".into()),
            bus: Some("NVMe".into()),
            smart: Some(Smart {
                passed: Some(true),
                temperature: Some(41),
                temperature_limit: Some(82),
                temperature_highest: Some(63),
                wear_percent: Some(4),
                ..Smart::default()
            }),
            ..Drive::default()
        }],
    }
}

fn plain(info: &DiskInfo, inspection: &Inspection) -> Vec<String> {
    let findings = assess(info, inspection);
    page(info, inspection, &findings, Paint::new(false), 80)
}

fn section<'a>(lines: &'a [String], title: &str) -> Vec<&'a str> {
    let start = format!("  {title} ─");
    let lines = lines.iter().map(String::as_str);
    let section = lines.skip_while(|line| !line.starts_with(&start)).skip(1);
    section.take_while(|line| !line.ends_with("──")).collect()
}

#[test]
fn a_healthy_ssd_below_a_volume() {
    let inspection = Inspection {
        volumes: vec![Ok(LogicalVolume {
            name: "root".into(),
            group: "my-vg".into(),
            layout: "linear".into(),
            data_percent: None,
            group_size: 200 * GIB,
            group_free: 100 * GIB,
            group_devices: 1,
        })],
        ..Inspection::default()
    };
    let lines = plain(&ssd(), &inspection);
    assert_eq!(
        lines[1],
        format!("  my--vg-root{}✔ HEALTHY", " ".repeat(58))
    );
    assert_eq!(
        lines[2],
        "  logical volume · 100.0 GiB · ext4 · mounted at /"
    );
    assert_eq!(
        section(&lines, "Layers"),
        [
            "  nvme0n1              drive            100.0 GiB  Samsung SSD 990 PRO",
            "  └─ nvme0n1p3         partition        100.0 GiB",
            "     └─ my--vg-root ◀  logical volume   100.0 GiB  ext4  /",
            "",
        ]
    );
    assert_eq!(
        section(&lines, "Space"),
        [
            "  /                ██████████████░░░░░░░░░░   60%  40.0 GiB free of 100.0 GiB",
            "  group my-vg      ████████████░░░░░░░░░░░░   50%  \
             100.0 GiB of 200.0 GiB not given to a volume",
            "",
        ]
    );
    let health = section(&lines, "Health of nvme0n1");
    assert_eq!(
        health[1],
        "  Temperature      ████████████░░░░░░░░░░░░  41 °C, the limit is 82 °C"
    );
    assert_eq!(health[2], "  Hottest so far   63 °C");
    assert!(lines.contains(&"  Capacity         1.0 TB (931.5 GiB)".to_string()));
}

#[test]
fn what_is_good_to_know_leaves_a_disk_healthy() {
    let mut info = ssd();
    let physical = Drive {
        raid: Some(RaidRole::Physical(0)),
        ..info.drives[0].clone()
    };
    info.drives[0].raid = Some(RaidRole::Array(0));
    info.drives[0].smart = None;
    info.drives.push(physical);
    let lines = plain(&info, &Inspection::default());
    assert!(lines[1].ends_with("✔ HEALTHY"));
    assert!(lines[4].starts_with("  • nvme0n1: the RAID controller hides"));
}

#[test]
fn a_volume_without_a_copy_needs_attention_on_sound_drives() {
    let mut info = ssd();
    info.layers[2].needed_drives = vec!["nvme0n1".into(), "nvme1n1".into()];
    let lines = plain(&info, &Inspection::default());
    assert!(lines[1].ends_with("▲ NEEDS ATTENTION"));
    let expected = "  ▲ my--vg-root: on 2 drives without a copy: it is lost if one of them fails";
    assert_eq!(lines[4], expected);
}

#[test]
fn a_failing_hdd_names_every_reason_first() {
    let mut info = ssd();
    let attribute = |id, name: &str, raw: u64, failed| Attribute {
        id,
        name: name.to_string(),
        value: 1,
        worst: 1,
        threshold: 5,
        raw,
        raw_text: raw.to_string(),
        failed,
    };
    info.drives[0].set_smart(Smart {
        passed: Some(false),
        rotation_rpm: Some(7200),
        power_on_hours: Some(79_028),
        attributes: vec![
            attribute(5, "Reallocated_Sector_Ct", 1975, AttributeFailure::Now),
            attribute(12, "Power_Cycle_Count", 86, AttributeFailure::Never),
            attribute(197, "Current_Pending_Sector", 8, AttributeFailure::Never),
        ],
        self_tests: vec![SelfTestEntry {
            kind: "Extended offline".into(),
            is_extended: true,
            status: "Completed: read failure".into(),
            passed: Some(false),
            hours: Some(65_540),
            failed_block: Some(7),
        }],
        ..Smart::default()
    });
    let lines = plain(&info, &Inspection::default());
    assert!(lines[1].ends_with("✘ FAILING"));
    assert!(lines[4].starts_with("  ✘ nvme0n1: the drive expects to fail soon"));
    assert!(lines.contains(&"  Kind             HDD, 7200 rotations per minute".to_string()));
    let health = section(&lines, "Health of nvme0n1");
    let marks: Vec<&str> = health
        .iter()
        .filter(|line| line.contains("     5  "))
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert_eq!(marks, ["✘", "✔", "▲"]);
    assert_eq!(
        health.iter().rfind(|line| !line.is_empty()),
        Some(&"  ✘ Extended offline    at 65540 h, 1.5 years of use ago  Completed: read failure")
    );
}

#[test]
fn results_are_shown_with_a_chart_of_the_device() {
    let inspection = Inspection {
        tests: Some(TestResults {
            level: TestLevel::Full,
            speed: Ok(Speed {
                places: vec![Some(200 << 20), Some(100 << 20), None],
                average: 150 << 20,
                latency: Some(Latency {
                    median: Duration::from_micros(8_100),
                    slowest: Duration::from_millis(21),
                    rate: 120,
                }),
                failed_reads: 1,
            }),
            self_tests: vec![("nvme0n1".into(), Outcome::NotRun("no log".into()))],
            surface: Some(Ok(Surface {
                places: vec![],
                checked: 100 * GIB,
                bad_blocks: vec![4096, 8192],
                stopped: false,
            })),
            stuck_at: None,
        }),
        ..Inspection::default()
    };
    let lines = plain(&ssd(), &inspection);
    assert_eq!(
        section(&lines, "Tests"),
        [
            "  Self-test nvme0n1  ? no result: no log",
            "  Surface          ✘ 4 KiB blocks in 100.0 GiB that cannot be read: 2",
            "  First at byte    4096, 8192",
            "",
            "  Read speed       ✘ 150.0 MiB/s on average, failed reads: 1",
            "  Small reads      8.10 ms each, the slowest 1% over 21.00 ms; 120 per second",
            "",
            "      200.0 MiB/s │█",
            "                  │█",
            "                  │██",
            "                0 │██×",
            "                   start of the deviceend",
        ]
    );
    assert!(lines[1].ends_with("✘ FAILING"));
}

#[test]
fn an_array_is_drawn_on_each_of_its_drives() {
    let mut array = layer("md0", LayerKind::Raid, &["sda", "sdb"]);
    array.degraded = true;
    let info = DiskInfo {
        selected: "md0".into(),
        layers: vec![
            layer("sda", LayerKind::Drive, &[]),
            layer("sdb", LayerKind::Drive, &[]),
            array,
        ],
        drives: Vec::new(),
    };
    let lines = plain(&info, &Inspection::default());
    let tree = section(&lines, "Layers");
    assert_eq!(tree[1], tree[3]);
    assert!(tree[1].starts_with("  └─ md0 ◀"));
    assert!(tree[1].ends_with("degraded"));
}

#[test]
fn several_drives_are_compared() {
    let mut info = ssd();
    let drive = |id: &str, serial: &str, smart: Option<Smart>| Drive {
        id: id.into(),
        serial: Some(serial.into()),
        smart,
        ..Drive::default()
    };
    let smart = Smart {
        passed: Some(true),
        temperature: Some(55),
        temperature_limit: Some(60),
        power_on_hours: Some(84_026),
        bytes_written: Some(60 << 40),
        ..Smart::default()
    };
    info.drives = vec![
        drive("sda", "ABC123", Some(smart)),
        drive("sdb", "ABC124", None),
    ];
    let lines = plain(&info, &Inspection::default());
    assert_eq!(
        section(&lines, "Drives"),
        [
            "    DRIVE  SERIAL NUMBER  HAS RUN FOR  TEMPERATURE  WRITTEN",
            "  ▲ sda    ABC123         9.6 years    55 °C        60.0 TiB",
            "  ? sdb    ABC124         ?            ?            ?",
            "",
        ]
    );
    let lines = plain(&ssd(), &Inspection::default());
    assert_eq!(section(&lines, "Drives"), Vec::<&str>::new());
}

#[test]
fn the_drives_behind_an_array_are_compared_without_it() {
    let mut info = ssd();
    let physical = |id: &str| Drive {
        id: id.into(),
        raid: Some(RaidRole::Physical(0)),
        smart: info.drives[0].smart.clone(),
        ..Drive::default()
    };
    let behind = [physical("megaraid0-8"), physical("megaraid0-9")];
    info.drives[0].raid = Some(RaidRole::Array(0));
    info.drives[0].smart = None;
    info.drives.extend(behind);
    let lines = plain(&info, &Inspection::default());
    assert!(lines[1].ends_with("✔ HEALTHY"));
    assert_eq!(
        section(&lines, "Drives"),
        [
            "    DRIVE        SERIAL NUMBER  HAS RUN FOR  TEMPERATURE  WRITTEN",
            "  ✔ megaraid0-8  ?              ?            41 °C        ?",
            "  ✔ megaraid0-9  ?              ?            41 °C        ?",
            "",
        ]
    );
    assert!(lines.contains(&"  Kind             RAID array".to_string()));
    assert!(lines.contains(&"  Place            behind RAID controller 0".to_string()));
}

#[test]
fn an_sd_card_says_how_to_check_it() {
    let info = DiskInfo {
        selected: "disk18".into(),
        layers: vec![layer("disk18", LayerKind::Drive, &[])],
        drives: vec![Drive {
            id: "disk18".into(),
            medium: Some(Medium::SdCard),
            removable: true,
            ..Drive::default()
        }],
    };
    let lines = plain(&info, &Inspection::default());
    assert!(lines[1].ends_with("? HEALTH UNKNOWN"));
    assert!(lines[3].starts_with("  An SD card"));
    assert!(lines[3].chars().count() <= 80);
    assert!(lines.contains(&"  Kind             SD card, removable".to_string()));
}

#[test]
fn a_usb_stick_that_was_read_is_not_told_to_be_read() {
    let mut info = ssd();
    info.drives[0].medium = Some(Medium::Flash);
    info.drives[0].smart = None;
    let line = |bad_blocks: Option<Vec<u64>>| {
        let tests = bad_blocks.map(|bad_blocks| TestResults {
            level: TestLevel::Full,
            speed: Err("no".into()),
            self_tests: vec![],
            surface: Some(Ok(Surface {
                places: vec![],
                checked: 100 * GIB,
                bad_blocks,
                stopped: false,
            })),
            stuck_at: None,
        });
        let inspection = Inspection {
            tests,
            ..Inspection::default()
        };
        plain(&info, &inspection)[3].clone()
    };
    assert!(line(None).contains("--allow-full-test"));
    assert!(line(Some(vec![])).starts_with("  All of it can be read"));
    assert_eq!(line(Some(vec![4096])), "");
}

#[test]
fn an_age_is_told_in_years_from_the_first_one_on() {
    assert_eq!(drive::format_age(8765), "365 days");
    assert_eq!(drive::format_age(8766), "1.0 years");
    assert_eq!(drive::format_age(13_488), "1.5 years");
}

#[test]
fn colours_do_not_change_the_text() {
    let info = ssd();
    let colored = page(&info, &Inspection::default(), &[], Paint::new(true), 80);
    let mut text = colored.join("\n");
    assert!(text.contains('\u{1b}'));
    while let Some(start) = text.find('\u{1b}') {
        let end = text[start..].find('m').unwrap() + start;
        text.replace_range(start..=end, "");
    }
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    assert_eq!(lines, plain(&info, &Inspection::default()));
}

#[test]
fn a_long_path_keeps_its_end() {
    assert_eq!(shorten("/home"), "/home");
    let long = format!("/run/{}/disk", "x".repeat(40));
    let short = shorten(&long);
    assert_eq!(short.chars().count(), 32);
    assert!(short.starts_with('…') && short.ends_with("/disk"));
}
