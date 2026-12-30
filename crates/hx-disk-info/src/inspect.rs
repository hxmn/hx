//! The part of `hx disk-info` that may need root (ADR-0016).

use std::error::Error;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::{DiskInfo, Drive, LayerKind};
use crate::raid::{PhysicalDrive, read_physical};
use crate::smart::{self, Address, Smart, read_smart};
use crate::testing::self_test::{Candidate, Outcome, run_self_tests};
use crate::testing::speed::{Speed, measure_speed};
use crate::testing::surface::{Surface, read_surface};
use crate::testing::{Progress, RawDevice, TestError, TestLevel};
use crate::volume::{Encryption, LogicalVolume, read_encryption, read_volume};

/// The subcommand of hx that answers a [`Request`] as root.
pub const SUBCOMMAND: &str = "__disk-info-root";

const STUCK: &str = "the device had stopped answering";

/// What to find out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// The id and the path of each drive to ask for its health.
    pub drives: Vec<(String, PathBuf)>,
    /// The RAID controllers whose drives are asked for their health.
    pub controllers: Vec<u32>,
    /// Logical volumes.
    pub volumes: Vec<PathBuf>,
    /// Names of opened encrypted devices.
    pub encrypted: Vec<String>,
    /// The test the user has allowed.
    pub test: Option<TestRequest>,
}

/// A test of a device and of the drives below it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestRequest {
    /// How much is tested.
    pub level: TestLevel,
    /// The device that is read.
    pub path: PathBuf,
    /// Its size in bytes.
    pub size: u64,
}

/// What was found out. An `Err` says why something was not.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inspection {
    /// The drives behind each RAID controller.
    pub physical: Vec<(u32, Result<Vec<PhysicalDrive>, String>)>,
    /// The health of each drive, also of those behind a controller.
    pub smart: Vec<(String, Result<Smart, String>)>,
    /// The logical volumes.
    pub volumes: Vec<Result<LogicalVolume, String>>,
    /// The encrypted devices.
    pub encrypted: Vec<Result<Encryption, String>>,
    /// The results of the tests.
    pub tests: Option<TestResults>,
}

/// The results of the tests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestResults {
    /// How much was tested.
    pub level: TestLevel,
    /// How fast the device is.
    pub speed: Result<Speed, String>,
    /// How the self-test of each drive ended.
    pub self_tests: Vec<(String, Outcome)>,
    /// The read of every byte, where it was needed.
    pub surface: Option<Result<Surface, String>>,
    /// The byte at which the device stopped answering, which ended the tests.
    pub stuck_at: Option<u64>,
}

impl Request {
    /// What to find out about `info`, given the programs that are installed.
    #[must_use]
    pub fn new(info: &DiskInfo, level: Option<TestLevel>) -> Self {
        let of_kind = |kind| info.layers.iter().filter(move |layer| layer.kind == kind);
        let is_asked = smart::is_installed() || level.is_some();
        let drives = info.drives.iter();
        let drives = drives.filter(|drive| is_asked && drive.supports_smart());
        let mut controllers: Vec<u32> =
            drives.clone().filter_map(Drive::array_controller).collect();
        controllers.sort_unstable();
        controllers.dedup();
        let drives = drives.filter(|drive| drive.array_controller().is_none());
        let selected = info.selected_layer();
        Self {
            drives: drives
                .map(|drive| (drive.id.clone(), drive.path.clone()))
                .collect(),
            controllers,
            volumes: of_kind(LayerKind::Lvm)
                .map(|layer| layer.path.clone())
                .collect(),
            encrypted: of_kind(LayerKind::Crypt)
                .map(|layer| layer.name.clone())
                .collect(),
            test: level.zip(selected).map(|(level, layer)| TestRequest {
                level,
                path: layer.path.clone(),
                size: layer.size.unwrap_or(0),
            }),
        }
    }

    /// Nothing is asked for.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl Inspection {
    /// Adds the health of the drives to `info`, and the drives behind a RAID
    /// controller.
    pub fn add_health(&self, info: &mut DiskInfo) {
        let physical = self.physical.iter();
        let physical = physical.filter_map(|(_, drives)| drives.as_ref().ok());
        let physical = physical.flatten().map(PhysicalDrive::to_drive);
        info.drives.extend(physical);
        for (id, smart) in &self.smart {
            let drive = info.drives.iter_mut().find(|drive| drive.id == *id);
            if let Some((drive, smart)) = drive.zip(smart.as_ref().ok()) {
                drive.set_smart(smart.clone());
            }
        }
    }
}

impl TestResults {
    /// A test has found something wrong.
    #[must_use]
    pub fn has_failed(&self) -> bool {
        let is_failed = |(_, outcome): &(_, Outcome)| matches!(outcome, Outcome::Failed(_));
        self.stuck_at.is_some()
            || self.self_tests.iter().any(is_failed)
            || matches!(&self.speed, Ok(speed) if speed.failed_reads > 0)
            || matches!(&self.surface, Some(Ok(surface)) if surface.has_failed())
    }

    /// Not one test has a result.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        let is_missing = |(_, outcome): &(_, Outcome)| matches!(outcome, Outcome::NotRun(_));
        self.speed.is_err()
            && self.self_tests.iter().all(is_missing)
            && !matches!(self.surface, Some(Ok(_)))
    }
}

/// Whether this process runs as root.
#[must_use]
pub fn is_root() -> bool {
    rustix::process::geteuid().is_root()
}

/// Finds out what `request` asks for. `report` hears how far the tests are.
pub fn inspect(request: &Request, report: &mut dyn FnMut(Progress)) -> Inspection {
    let controllers = request.controllers.iter();
    let physical: Vec<_> = controllers
        .map(|id| (*id, read_physical(*id).map_err(|err| chain(&err))))
        .collect();
    let addresses = addresses(request, &physical);
    let mut inspection = Inspection {
        physical,
        smart: read_health(&addresses),
        volumes: request
            .volumes
            .iter()
            .map(|path| read_volume(path).map_err(|err| chain(&err)))
            .collect(),
        encrypted: request
            .encrypted
            .iter()
            .map(|name| read_encryption(name).map_err(|err| chain(&err)))
            .collect(),
        tests: None,
    };
    if let Some(test) = &request.test {
        let tests = run_tests(test, &addresses, &inspection, report);
        if tests.stuck_at.is_none() {
            inspection.smart = read_health(&addresses);
        }
        inspection.tests = Some(tests);
    }
    inspection
}

fn addresses(
    request: &Request,
    physical: &[(u32, Result<Vec<PhysicalDrive>, String>)],
) -> Vec<(String, Address)> {
    let drives = request.drives.iter();
    let drives = drives.map(|(id, path)| (id.clone(), path.clone().into()));
    let physical = physical.iter().filter_map(|(_, it)| it.as_ref().ok());
    let physical = physical.flatten().map(|it| (it.id(), it.address()));
    drives.chain(physical).collect()
}

fn read_health(addresses: &[(String, Address)]) -> Vec<(String, Result<Smart, String>)> {
    let read = |address| read_smart(address).map_err(|err| chain(&err));
    let drives = addresses.iter();
    drives
        .map(|(id, address)| (id.clone(), read(address)))
        .collect()
}

fn run_tests(
    test: &TestRequest,
    addresses: &[(String, Address)],
    inspection: &Inspection,
    report: &mut dyn FnMut(Progress),
) -> TestResults {
    let mut device = RawDevice::open(&test.path, test.size).map_err(|err| chain(&err));
    let speed = with_device(&mut device, |device| measure_speed(device, report));
    let drives = addresses.iter().zip(&inspection.smart);
    let drives: Vec<Candidate> = drives
        .map(|((id, address), (_, smart))| Candidate {
            id: id.clone(),
            address: address.clone(),
            smart: smart.as_ref().map_err(String::as_str),
        })
        .collect();
    let is_stuck = matches!(&device, Ok(device) if device.stuck_at().is_some());
    let self_tests = if is_stuck {
        let skip = |drive: &Candidate| (drive.id.clone(), Outcome::NotRun(STUCK.to_string()));
        drives.iter().map(skip).collect()
    } else {
        run_self_tests(&drives, test.level, report)
    };
    let has_result = |(_, outcome): &(_, Outcome)| !matches!(outcome, Outcome::NotRun(_));
    let is_covered = !self_tests.is_empty() && self_tests.iter().all(has_result);
    let surface = (test.level == TestLevel::Full && !is_covered)
        .then(|| with_device(&mut device, |device| read_surface(device, report)));
    TestResults {
        level: test.level,
        speed,
        self_tests,
        surface,
        stuck_at: device.ok().and_then(|device| device.stuck_at()),
    }
}

fn with_device<T>(
    device: &mut Result<RawDevice, String>,
    test: impl FnOnce(&mut RawDevice) -> Result<T, TestError>,
) -> Result<T, String> {
    match device {
        Ok(device) if device.stuck_at().is_some() => Err(STUCK.to_string()),
        Ok(device) => test(device).map_err(|err| chain(&err)),
        Err(reason) => Err(reason.clone()),
    }
}

fn chain(error: &dyn Error) -> String {
    match error.source() {
        Some(source) => format!("{error}: {}", chain(source)),
        None => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Layer, Medium, RaidRole};

    fn layer(name: &str, kind: LayerKind) -> Layer {
        Layer {
            id: name.to_string(),
            name: name.to_string(),
            path: format!("/dev/{name}").into(),
            kind,
            size: Some(10),
            ..Layer::default()
        }
    }

    fn info(is_virtual: bool, layers: Vec<Layer>) -> DiskInfo {
        DiskInfo {
            selected: "sda".into(),
            layers,
            drives: vec![Drive {
                id: "sda".into(),
                path: "/dev/sda".into(),
                is_virtual,
                ..Drive::default()
            }],
        }
    }

    #[test]
    fn a_virtual_drive_needs_no_root() {
        let info = info(true, vec![layer("sda", LayerKind::Drive)]);
        assert!(Request::new(&info, None).is_empty());
        let request = Request::new(&info, Some(TestLevel::Lite));
        assert_eq!(request.drives, []);
        assert_eq!(request.test.unwrap().size, 10);
    }

    #[test]
    fn an_sd_card_is_read_but_not_asked_for_its_health() {
        let mut info = info(false, vec![layer("sda", LayerKind::Drive)]);
        info.drives[0].medium = Some(Medium::SdCard);
        assert!(Request::new(&info, None).is_empty());
        let request = Request::new(&info, Some(TestLevel::Full));
        assert_eq!(request.drives, []);
        assert_eq!(request.test.unwrap().path, PathBuf::from("/dev/sda"));
    }

    #[test]
    fn volumes_and_encrypted_devices_are_asked_for() {
        let layers = vec![
            layer("sda", LayerKind::Drive),
            layer("luks", LayerKind::Crypt),
            layer("root", LayerKind::Lvm),
        ];
        let request = Request::new(&info(false, layers), Some(TestLevel::Full));
        assert_eq!(request.drives, [("sda".into(), "/dev/sda".into())]);
        assert_eq!(request.volumes, [PathBuf::from("/dev/root")]);
        assert_eq!(request.encrypted, ["luks"]);
        let json = serde_json::to_string(&request).unwrap();
        assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), request);
    }

    #[test]
    fn the_drives_behind_an_array_are_asked_instead_of_it() {
        let mut info = info(false, vec![layer("sda", LayerKind::Drive)]);
        info.drives[0].raid = Some(RaidRole::Array(0));
        info.drives.push(Drive {
            id: "sdb".into(),
            ..info.drives[0].clone()
        });
        let request = Request::new(&info, Some(TestLevel::Lite));
        assert_eq!(request.drives, []);
        assert_eq!(request.controllers, [0]);

        let physical = PhysicalDrive {
            controller: 0,
            number: 8,
        };
        let found = [(0, Ok(vec![physical.clone()])), (1, Err("none".into()))];
        let addresses = addresses(&request, &found);
        assert_eq!(addresses, [("megaraid0-8".into(), physical.address())]);

        let smart = Smart {
            capacity: Some(4000),
            rotation_rpm: Some(0),
            ..Smart::default()
        };
        let inspection = Inspection {
            physical: found.to_vec(),
            smart: vec![("megaraid0-8".into(), Ok(smart))],
            ..Inspection::default()
        };
        inspection.add_health(&mut info);
        assert_eq!(info.drives.len(), 3);
        assert_eq!(info.drives[0].smart, None);
        assert_eq!(info.drives[2].raid, Some(RaidRole::Physical(0)));
        assert_eq!(info.drives[2].size, Some(4000));
        assert_eq!(info.drives[2].medium, Some(Medium::Ssd));
    }

    #[test]
    fn a_device_that_stopped_answering_is_not_tested_again() {
        let open = || {
            Ok(|_: &mut [u8], _| {
                std::thread::sleep(std::time::Duration::from_mins(1));
                Ok(())
            })
        };
        let limit = std::time::Duration::from_millis(50);
        let mut device = Ok(RawDevice::start(1 << 20, limit, open).unwrap());
        let test = |device: &mut RawDevice| measure_speed(device, &mut |_| {});
        let error = with_device(&mut device, test).unwrap_err();
        assert!(error.starts_with("cannot read the device: it did not answer"));
        assert_eq!(with_device(&mut device, test).unwrap_err(), STUCK);
    }

    #[test]
    fn results_say_whether_a_test_failed_or_none_ran() {
        let mut results = TestResults {
            level: TestLevel::Lite,
            speed: Err("no".into()),
            self_tests: vec![("sda".into(), Outcome::NotRun("no".into()))],
            surface: None,
            stuck_at: None,
        };
        assert!(results.is_empty() && !results.has_failed());
        results.stuck_at = Some(4096);
        assert!(results.has_failed());
        results.stuck_at = None;
        results.self_tests = vec![("sda".into(), Outcome::Failed("bad".into()))];
        assert!(!results.is_empty() && results.has_failed());
    }
}
