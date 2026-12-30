//! What a drive says about its health, read with `smartctl`.

mod parse;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::tool::{find_tool, run_tool};

/// The bytes in one data unit of `NVMe`.
pub const DATA_UNIT: u64 = 512_000;

const USED_WRONGLY: i32 = 0b01;
const NOT_OPENED: i32 = 0b10;

/// How `smartctl` reaches a drive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Address {
    /// The device it opens.
    pub path: PathBuf,
    /// How it talks to it, such as `megaraid,8`. Without it, it finds out.
    pub protocol: Option<String>,
}

impl From<PathBuf> for Address {
    fn from(path: PathBuf) -> Self {
        Self {
            path,
            protocol: None,
        }
    }
}

/// The health of a drive. `None` means that the drive does not say.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Smart {
    /// The verdict of the drive itself.
    pub passed: Option<bool>,
    /// The model name.
    pub model: Option<String>,
    /// The product line.
    pub family: Option<String>,
    /// The serial number.
    pub serial: Option<String>,
    /// The firmware version.
    pub firmware: Option<String>,
    /// Its size in bytes.
    pub capacity: Option<u64>,
    /// The size of its case.
    pub form_factor: Option<String>,
    /// The version of its protocol.
    pub standard: Option<String>,
    /// The speed of its connection.
    pub connection: Option<String>,
    /// Rotations per minute; 0 for an SSD.
    pub rotation_rpm: Option<u64>,
    /// Degrees Celsius.
    pub temperature: Option<i64>,
    /// The temperature at which the drive warns.
    pub temperature_limit: Option<i64>,
    /// The highest temperature it has ever had.
    pub temperature_highest: Option<i64>,
    /// Hours it has run.
    pub power_on_hours: Option<u64>,
    /// How often it was switched on.
    pub power_cycles: Option<u64>,
    /// How often it lost power without warning.
    pub unsafe_shutdowns: Option<u64>,
    /// Percent of the rated endurance that is used; can exceed 100.
    pub wear_percent: Option<u64>,
    /// Percent of the spare blocks that are left.
    pub spare_percent: Option<u64>,
    /// The drive warns below this.
    pub spare_threshold: Option<u64>,
    /// Bytes read in its life.
    pub bytes_read: Option<u64>,
    /// Bytes written in its life.
    pub bytes_written: Option<u64>,
    /// Data that could not be read or written.
    pub media_errors: Option<u64>,
    /// SCSI: sectors that went bad since the drive was made.
    pub grown_defects: Option<u64>,
    /// `NVMe`: a bit for each thing the drive warns about.
    pub critical_warning: u64,
    /// ATA: its attributes.
    pub attributes: Vec<Attribute>,
    /// Its latest self-tests, the newest first.
    pub self_tests: Vec<SelfTestEntry>,
    /// Percent that is left of a self-test under way.
    pub test_remaining: Option<u64>,
    /// Whether it has self-tests.
    pub has_self_tests: Option<bool>,
    /// Minutes the short and the extended self-test take.
    pub test_minutes: Option<(u64, u64)>,
}

/// A numbered value that an ATA drive reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attribute {
    /// Its number.
    pub id: u64,
    /// Its name, as `smartctl` knows it.
    pub name: String,
    /// How good it is; higher is better.
    pub value: u64,
    /// The lowest value so far.
    pub worst: u64,
    /// The drive fails at this value.
    pub threshold: u64,
    /// The count behind the value.
    pub raw: u64,
    /// The count as people read it.
    pub raw_text: String,
    /// Whether the value has reached the threshold.
    pub failed: AttributeFailure,
}

/// Whether an attribute has reached its threshold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttributeFailure {
    /// It has not.
    Never,
    /// It had, and has recovered.
    Past,
    /// It has.
    Now,
}

/// A self-test in the log of a drive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelfTestEntry {
    /// Which test, in the words of the drive.
    pub kind: String,
    /// It was an extended one.
    pub is_extended: bool,
    /// How it ended, in the words of the drive.
    pub status: String,
    /// `None` when it was stopped before the end.
    pub passed: Option<bool>,
    /// The hours the drive had run.
    pub hours: Option<u64>,
    /// The first block that could not be read.
    pub failed_block: Option<u64>,
}

/// Why there is no SMART.
#[derive(Debug, thiserror::Error)]
pub enum SmartError {
    /// `smartctl` is not installed.
    #[error("smartctl is not installed")]
    Missing,
    /// It could not be started.
    #[error("cannot run smartctl")]
    Run(#[from] std::io::Error),
    /// It printed something else than a report.
    #[error("cannot understand smartctl")]
    Parse(#[from] serde_json::Error),
    /// The drive has no SMART, or its USB adapter does not pass it on.
    #[error("the drive, or its USB adapter, does not answer SMART commands")]
    Unanswered,
    /// It said why not.
    #[error("{0}")]
    Refused(String),
}

/// Whether `smartctl` is installed.
#[must_use]
pub fn is_installed() -> bool {
    find_tool("smartctl").is_some()
}

/// Everything `smartctl` says about the drive at `address`.
///
/// # Errors
///
/// Fails when `smartctl` is missing or cannot talk to the drive.
pub fn read_smart(address: &Address) -> Result<Smart, SmartError> {
    // A USB adapter that smartctl does not know usually speaks SAT: docs/specs/SPEC-0008-disks.md
    match run_smartctl(&["-x"], address) {
        Err(SmartError::Refused(message)) if message.contains("USB bridge") => {
            run_smartctl(&["-x", "-d", "sat"], address)
        }
        result => result,
    }
}

/// The self-tests of the drive, the one under way included.
pub(crate) fn read_self_tests(address: &Address) -> Result<Smart, SmartError> {
    run_smartctl(&["-c", "-l", "selftest"], address)
}

/// Every drive `smartctl` finds, also behind some RAID controllers.
pub(crate) fn scan_addresses() -> Result<Vec<Address>, SmartError> {
    let tool = find_tool("smartctl").ok_or(SmartError::Missing)?;
    let output = run_tool(&tool, &["--json", "--scan"])?;
    let report = serde_json::from_slice(&output.stdout)?;
    Ok(parse::parse_addresses(&report))
}

pub(crate) fn start_self_test(address: &Address, is_extended: bool) -> Result<(), SmartError> {
    let kind = if is_extended { "long" } else { "short" };
    run_smartctl(&["-t", kind], address).map(drop)
}

fn refusal(message: String) -> SmartError {
    // It goes on with advice about its own flags: docs/specs/SPEC-0008-disks.md
    if message.contains("mandatory SMART command failed") {
        SmartError::Unanswered
    } else {
        SmartError::Refused(message)
    }
}

fn run_smartctl(args: &[&str], address: &Address) -> Result<Smart, SmartError> {
    let tool = find_tool("smartctl").ok_or(SmartError::Missing)?;
    let path = address.path.to_string_lossy();
    let protocol = address.protocol.as_deref();
    let protocol = protocol.map_or(vec![], |protocol| vec!["-d", protocol]);
    let output = run_tool(
        &tool,
        &[&["--json=co"], args, &protocol, &[&*path]].concat(),
    )?;
    let report = serde_json::from_slice(&output.stdout)?;
    let code = output.status.code().unwrap_or(USED_WRONGLY);
    let is_test = args.contains(&"-t");
    let failed = USED_WRONGLY | NOT_OPENED | if is_test { 0b100 } else { 0 };
    if code & failed != 0 {
        return Err(refusal(parse::error_message(&report)));
    }
    Ok(parse::parse_smart(&report))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drive_without_smart_is_not_answered_with_flags_of_smartctl() {
        let advice = "A mandatory SMART command failed: exiting. \
                      To continue, add one or more '-T permissive' options.";
        assert!(matches!(refusal(advice.into()), SmartError::Unanswered));
        let other = "/dev/sda: Unknown USB bridge [0x1234:0x5678]";
        assert_eq!(refusal(other.into()).to_string(), other);
    }
}
