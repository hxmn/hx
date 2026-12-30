//! The part of `hx disk-info` that may need root (ADR-0016).

use std::error::Error;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::{DiskInfo, LayerKind};
use crate::smart::{self, Smart, read_smart};
use crate::testing::self_test::{Candidate, Outcome, run_self_tests};
use crate::testing::speed::{Speed, measure_speed};
use crate::testing::surface::{Surface, read_surface};
use crate::testing::{Progress, TestLevel};
use crate::volume::{Encryption, LogicalVolume, read_encryption, read_volume};

/// The subcommand of hx that answers a [`Request`] as root.
pub const SUBCOMMAND: &str = "__disk-info-root";

/// What to find out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// The id and the path of each drive to ask for its health.
    pub drives: Vec<(String, PathBuf)>,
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
    /// The health of each drive.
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
}

impl Request {
    /// What to find out about `info`, given the programs that are installed.
    #[must_use]
    pub fn new(info: &DiskInfo, level: Option<TestLevel>) -> Self {
        let of_kind = |kind| info.layers.iter().filter(move |layer| layer.kind == kind);
        let drives = info.drives.iter().filter(|drive| !drive.is_virtual);
        let drives = drives.map(|drive| (drive.id.clone(), drive.path.clone()));
        let selected = info.selected_layer();
        Self {
            drives: drives
                .filter(|_| smart::is_installed() || level.is_some())
                .collect(),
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

impl TestResults {
    /// A test has found something wrong.
    #[must_use]
    pub fn has_failed(&self) -> bool {
        let is_failed = |(_, outcome): &(_, Outcome)| matches!(outcome, Outcome::Failed(_));
        let has_bad_blocks = |surface: &Surface| !surface.bad_blocks.is_empty();
        self.self_tests.iter().any(is_failed)
            || matches!(&self.speed, Ok(speed) if speed.failed_reads > 0)
            || matches!(&self.surface, Some(Ok(surface)) if has_bad_blocks(surface))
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
    let mut inspection = Inspection {
        smart: read_health(request),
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
        inspection.tests = Some(run_tests(test, request, &inspection, report));
        inspection.smart = read_health(request);
    }
    inspection
}

fn read_health(request: &Request) -> Vec<(String, Result<Smart, String>)> {
    let drives = request.drives.iter();
    drives
        .map(|(id, path)| (id.clone(), read_smart(path).map_err(|err| chain(&err))))
        .collect()
}

fn run_tests(
    test: &TestRequest,
    request: &Request,
    inspection: &Inspection,
    report: &mut dyn FnMut(Progress),
) -> TestResults {
    let speed = measure_speed(&test.path, test.size, report);
    let drives = request.drives.iter().zip(&inspection.smart);
    let drives: Vec<Candidate> = drives
        .map(|((id, path), (_, smart))| Candidate {
            id: id.clone(),
            path: path.clone(),
            smart: smart.as_ref().map_err(String::as_str),
        })
        .collect();
    let self_tests = run_self_tests(&drives, test.level, report);
    let has_result = |(_, outcome): &(_, Outcome)| !matches!(outcome, Outcome::NotRun(_));
    let is_covered = !self_tests.is_empty() && self_tests.iter().all(has_result);
    let surface = (test.level == TestLevel::Full && !is_covered)
        .then(|| read_surface(&test.path, test.size, report).map_err(|err| chain(&err)));
    TestResults {
        level: test.level,
        speed: speed.map_err(|err| chain(&err)),
        self_tests,
        surface,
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
    use crate::model::{Drive, Layer};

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
    fn results_say_whether_a_test_failed_or_none_ran() {
        let mut results = TestResults {
            level: TestLevel::Lite,
            speed: Err("no".into()),
            self_tests: vec![("sda".into(), Outcome::NotRun("no".into()))],
            surface: None,
        };
        assert!(results.is_empty() && !results.has_failed());
        results.self_tests = vec![("sda".into(), Outcome::Failed("bad".into()))];
        assert!(!results.is_empty() && results.has_failed());
    }
}
