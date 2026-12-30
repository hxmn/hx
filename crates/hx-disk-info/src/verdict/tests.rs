use super::*;
use crate::inspect::TestResults;
use crate::model::{Drive, Filesystem, Medium, Mount, Space};
use crate::smart::{Attribute, AttributeFailure, SelfTestEntry, Smart};
use crate::testing::TestLevel;
use crate::testing::surface::Surface;

fn info(smart: Smart) -> DiskInfo {
    DiskInfo {
        selected: "sda".into(),
        layers: vec![Layer {
            id: "sda".into(),
            name: "sda".into(),
            ..Layer::default()
        }],
        drives: vec![Drive {
            id: "sda".into(),
            medium: Some(Medium::Hdd),
            smart: Some(smart),
            ..Drive::default()
        }],
    }
}

fn sound() -> Smart {
    Smart {
        passed: Some(true),
        ..Smart::default()
    }
}

fn judge(info: &DiskInfo) -> (Verdict, Vec<String>) {
    let findings = assess(info, &Inspection::default());
    let texts = findings.iter().map(|finding| finding.text.clone());
    (verdict(info, &findings), texts.collect())
}

fn attribute(id: u64, raw: u64, failed: AttributeFailure) -> Attribute {
    Attribute {
        id,
        name: "Some_Count".into(),
        value: 100,
        worst: 100,
        threshold: 10,
        raw,
        raw_text: raw.to_string(),
        failed,
    }
}

fn entry(is_extended: bool, passed: Option<bool>) -> SelfTestEntry {
    SelfTestEntry {
        kind: "x".into(),
        is_extended,
        status: "read failure".into(),
        passed,
        hours: Some(9),
        failed_block: None,
    }
}

#[test]
fn a_drive_is_good_only_when_it_says_so() {
    assert_eq!(judge(&info(sound())), (Verdict::Good, vec![]));
    assert_eq!(judge(&info(Smart::default())).0, Verdict::Unknown);
    let mut without = info(sound());
    without.drives[0].smart = None;
    assert_eq!(judge(&without).0, Verdict::Unknown);
}

#[test]
fn an_array_is_as_good_as_the_drives_behind_its_controller() {
    let mut info = info(sound());
    info.drives[0].smart = None;
    info.drives[0].raid = Some(RaidRole::Array(0));
    let (verdict, texts) = judge(&info);
    assert_eq!(verdict, Verdict::Unknown);
    assert!(texts[0].contains("whether one is missing"));

    let physical = |controller, smart| Drive {
        id: "megaraid0-8".into(),
        raid: Some(RaidRole::Physical(controller)),
        smart: Some(smart),
        ..Drive::default()
    };
    info.drives.push(physical(1, sound()));
    assert_eq!(judge(&info).0, Verdict::Unknown);
    info.drives.push(physical(0, sound()));
    assert_eq!(judge(&info).0, Verdict::Good);
    info.drives.push(physical(0, Smart::default()));
    assert_eq!(judge(&info).0, Verdict::Unknown);
    if let Some(smart) = &mut info.drives[2].smart {
        smart.passed = Some(false);
    }
    assert_eq!(judge(&info).0, Verdict::Failing);
}

#[test]
fn bad_sectors_outweigh_the_word_of_the_drive() {
    let smart = Smart {
        attributes: vec![
            attribute(5, 8, AttributeFailure::Never),
            attribute(194, 40, AttributeFailure::Never),
            attribute(197, 0, AttributeFailure::Never),
        ],
        ..sound()
    };
    let expected = vec!["bad sectors that were replaced: 8".to_string()];
    assert_eq!(judge(&info(smart)), (Verdict::Attention, expected));
}

#[test]
fn an_old_read_error_is_not_called_a_present_one() {
    let smart = Smart {
        attributes: vec![attribute(198, 425, AttributeFailure::Never)],
        ..sound()
    };
    let expected = "sectors that the drive could not read, now or in the past: 425";
    assert_eq!(judge(&info(smart)).1, [expected]);
}

#[test]
fn a_failing_drive_comes_first() {
    let smart = Smart {
        passed: Some(false),
        media_errors: Some(3),
        critical_warning: 0b100,
        wear_percent: Some(130),
        ..Smart::default()
    };
    let (verdict, texts) = judge(&info(smart));
    assert_eq!(verdict, Verdict::Failing);
    assert_eq!(texts.len(), 4);
    assert!(texts[0].contains("back up"));
    assert!(texts[1].contains("unreliable"));
}

#[test]
fn a_failed_extended_test_counts_until_another_one_passes() {
    let with = |self_tests| {
        info(Smart {
            self_tests,
            ..sound()
        })
    };
    let failed_long = [entry(false, Some(true)), entry(true, Some(false))];
    assert_eq!(judge(&with(failed_long.to_vec())).0, Verdict::Failing);
    let repeated = [entry(true, Some(true)), entry(true, Some(false))];
    assert_eq!(judge(&with(repeated.to_vec())).0, Verdict::Good);
    let aborted = [entry(true, None)];
    assert_eq!(judge(&with(aborted.to_vec())).0, Verdict::Good);
}

#[test]
fn a_temperature_is_compared_with_the_limit_of_the_drive() {
    let with = |temperature, temperature_limit| {
        info(Smart {
            temperature: Some(temperature),
            temperature_limit,
            ..sound()
        })
    };
    assert_eq!(judge(&with(59, None)).0, Verdict::Good);
    assert_eq!(judge(&with(60, None)).0, Verdict::Attention);
    assert_eq!(judge(&with(64, Some(70))).0, Verdict::Good);
    let near = "it is almost too hot: 65 °C, the limit is 70 °C".to_string();
    let expected = (Verdict::Attention, vec![near]);
    assert_eq!(judge(&with(65, Some(70))), expected);
    let (_, over) = judge(&with(70, Some(70)));
    assert_eq!(over, ["it is too hot: 70 °C, the limit is 70 °C"]);
}

#[test]
fn a_full_or_damaged_file_system_needs_attention() {
    let mut info = info(sound());
    info.layers[0].filesystem = Some(Filesystem {
        errors: Some(2),
        ..Filesystem::default()
    });
    info.layers[0].mounts = vec![Mount {
        path: "/".into(),
        options: "rw".into(),
        space: Some(Space {
            total: 1000,
            used: 930,
            available: 20,
        }),
    }];
    let (verdict, texts) = judge(&info);
    assert_eq!(verdict, Verdict::Attention);
    assert!(texts[0].contains("on record: 2"));
    assert_eq!(texts[1], "the file system is 98% full");
    info.layers[0].read_only = true;
    assert_eq!(judge(&info).1.len(), 1);
}

#[test]
fn a_volume_on_several_drives_is_as_safe_as_the_worst_of_them() {
    let mut info = info(sound());
    let volume = |id: &str, parent: &str| Layer {
        id: id.into(),
        name: id.into(),
        parents: vec![parent.into()],
        needed_drives: vec!["sda".into(), "sdb".into()],
        ..Layer::default()
    };
    info.layers.push(volume("root", "sda"));
    info.layers.push(volume("top", "root"));
    let findings = assess(&info, &Inspection::default());
    let [finding] = &findings[..] else {
        panic!("one finding expected");
    };
    assert_eq!(
        (finding.verdict, finding.subject.as_str()),
        (Verdict::Good, "root")
    );
    assert!(finding.text.starts_with("on 2 drives without a copy"));
    assert_eq!(verdict(&info, &findings), Verdict::Good);

    info.selected = "top".into();
    if let Some(smart) = &mut info.drives[0].smart {
        smart.temperature = Some(70);
    }
    let findings = assess(&info, &Inspection::default());
    let subjects = findings.iter().map(|finding| finding.subject.as_str());
    assert_eq!(subjects.collect::<Vec<_>>(), ["sda", "top"]);
    assert_eq!(findings[1].verdict, Verdict::Attention);
    info.drives[0].smart = None;
    let findings = assess(&info, &Inspection::default());
    assert_eq!(verdict(&info, &findings), Verdict::Unknown);
}

#[test]
fn a_failed_self_test_is_named_once() {
    let mut info = info(sound());
    let inspection = Inspection {
        tests: Some(TestResults {
            level: TestLevel::Lite,
            speed: Err("x".into()),
            self_tests: vec![("sda".into(), Outcome::Failed("read failure".into()))],
            surface: None,
            stuck_at: None,
        }),
        ..Inspection::default()
    };
    assert_eq!(assess(&info, &inspection).len(), 1);
    if let Some(smart) = &mut info.drives[0].smart {
        smart.self_tests = vec![entry(false, Some(false))];
    }
    assert_eq!(assess(&info, &inspection).len(), 1);
}

#[test]
fn a_device_that_stopped_answering_is_failing() {
    let info = info(sound());
    let inspection = Inspection {
        tests: Some(TestResults {
            level: TestLevel::Full,
            speed: Err("x".into()),
            self_tests: vec![],
            surface: Some(Ok(Surface {
                places: vec![],
                checked: 4096,
                bad_blocks: vec![],
                stopped: true,
            })),
            stuck_at: Some(4096),
        }),
        ..Inspection::default()
    };
    let findings = assess(&info, &inspection);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].verdict, Verdict::Failing);
    assert!(findings[0].text.contains("for 3 minutes at byte 4096"));
}

#[test]
fn a_share_is_rounded_up() {
    assert_eq!(percent(1, 1000), 1);
    assert_eq!(percent(500, 1000), 50);
    assert_eq!(percent(5, 0), 500);
}
