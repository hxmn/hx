use plist::{Dictionary, Value};

use super::{string, unsigned};
use crate::smart::{DATA_UNIT, Smart};

const ZERO_CELSIUS: i64 = 273;

/// The part of SMART that `diskutil info` shows.
pub fn from_info(info: &Dictionary) -> Option<Smart> {
    let passed = match string(info, "SMARTStatus")?.as_str() {
        "Verified" => true,
        "Failing" => false,
        _ => return None,
    };
    let empty = Dictionary::new();
    let details = info
        .get("SMARTDeviceSpecificKeysMayVaryNotGuaranteed")
        .and_then(Value::as_dictionary)
        .unwrap_or(&empty);
    // The two halves of a 128-bit number: docs/specs/SPEC-0008-disks.md
    let count = |key: &str| unsigned(details, &format!("{key}_0"));
    let temperature = unsigned(details, "TEMPERATURE").and_then(|kelvin| kelvin.try_into().ok());
    Some(Smart {
        passed: Some(passed),
        temperature: temperature.map(|kelvin: i64| kelvin - ZERO_CELSIUS),
        power_on_hours: count("POWER_ON_HOURS"),
        power_cycles: count("POWER_CYCLES"),
        unsafe_shutdowns: count("UNSAFE_SHUTDOWNS"),
        wear_percent: unsigned(details, "PERCENTAGE_USED"),
        spare_percent: unsigned(details, "AVAILABLE_SPARE"),
        spare_threshold: unsigned(details, "AVAILABLE_SPARE_THRESHOLD"),
        bytes_read: count("DATA_UNITS_READ").map(|units| units.saturating_mul(DATA_UNIT)),
        bytes_written: count("DATA_UNITS_WRITTEN").map(|units| units.saturating_mul(DATA_UNIT)),
        media_errors: count("MEDIA_ERRORS"),
        ..Smart::default()
    })
}
