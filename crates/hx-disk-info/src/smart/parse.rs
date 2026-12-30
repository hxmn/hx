use serde_json::Value;

use super::{Address, Attribute, AttributeFailure, DATA_UNIT, SelfTestEntry, Smart};

const NVME_HEALTH: &str = "/nvme_smart_health_information_log";
const IN_PROGRESS: u64 = 0xf;
const HOURS_IN_LOG: u64 = 1 << 16;
// What a SCSI device without a sensor reports: docs/specs/SPEC-0008-disks.md
const NO_SENSOR: i64 = 0;

pub fn error_message(report: &Value) -> String {
    let messages: Vec<&str> = list(report, "/smartctl/messages")
        .filter_map(|message| message.get("string")?.as_str())
        .collect();
    if !messages.is_empty() {
        return messages.join("; ");
    }
    let lines = list(report, "/smartctl/output").filter_map(Value::as_str);
    let last = lines.filter(|line| !line.trim().is_empty()).last();
    last.unwrap_or("smartctl gave no reason").trim().to_string()
}

pub fn parse_addresses(report: &Value) -> Vec<Address> {
    let devices = list(report, "/devices");
    devices
        .filter_map(|device| {
            Some(Address {
                path: text(device, "/name")?.into(),
                protocol: text(device, "/type"),
            })
        })
        .collect()
}

/// Reads the values that ATA, `NVMe` and SCSI drives have, each where its kind
/// of drive has it: docs/specs/SPEC-0008-disks.md
pub fn parse_smart(report: &Value) -> Smart {
    let health = |key: &str| number(report, &format!("{NVME_HEALTH}/{key}"));
    let attributes = parse_attributes(report);
    let raw = |id: u64, name: &str| {
        let mut known = attributes.iter();
        let found = known.find(|attribute| attribute.id == id && attribute.name.contains(name));
        found.map(|attribute| attribute.raw)
    };
    let sector = number(report, "/logical_block_size").unwrap_or(512);
    let sectors = |statistic: &str, id: u64, name: &str| {
        let count = device_statistic(report, statistic).or_else(|| raw(id, name))?;
        Some(count.saturating_mul(sector))
    };
    let units = |key: &str| health(key).map(|units| units.saturating_mul(DATA_UNIT));
    let (self_tests, test_remaining) = parse_self_tests(report);
    Smart {
        passed: report
            .pointer("/smart_status/passed")
            .and_then(Value::as_bool),
        model: text(report, "/model_name"),
        family: text(report, "/model_family"),
        serial: text(report, "/serial_number"),
        firmware: text(report, "/firmware_version").or_else(|| text(report, "/revision")),
        capacity: number(report, "/user_capacity/bytes"),
        form_factor: text(report, "/form_factor/name"),
        standard: text(report, "/sata_version/string")
            .or_else(|| {
                text(report, "/nvme_version/string").map(|version| format!("NVMe {version}"))
            })
            .or_else(|| text(report, "/scsi_version")),
        connection: parse_connection(report),
        rotation_rpm: number(report, "/rotation_rate"),
        temperature: report
            .pointer("/temperature/current")
            .or_else(|| report.pointer("/scsi_environmental_reports/temperature_1/current"))
            .and_then(Value::as_i64)
            .filter(|temperature| *temperature != NO_SENSOR),
        temperature_limit: [
            "/nvme_composite_temperature_threshold/warning",
            "/temperature/op_limit_max",
            "/temperature/drive_trip",
        ]
        .iter()
        .find_map(|path| report.pointer(path)?.as_i64())
        .filter(|limit| *limit > 0),
        temperature_highest: report
            .pointer("/temperature/lifetime_max")
            .and_then(Value::as_i64),
        power_on_hours: number(report, "/power_on_time/hours"),
        power_cycles: number(report, "/power_cycle_count"),
        unsafe_shutdowns: health("unsafe_shutdowns"),
        wear_percent: health("percentage_used")
            .or_else(|| number(report, "/endurance_used/current_percent"))
            .or_else(|| device_statistic(report, "Percentage Used Endurance Indicator")),
        spare_percent: health("available_spare"),
        spare_threshold: health("available_spare_threshold"),
        bytes_read: units("data_units_read")
            .or_else(|| sectors("Logical Sectors Read", 242, "Total_LBAs_Read"))
            .or_else(|| gigabytes(report, "read")),
        bytes_written: units("data_units_written")
            .or_else(|| sectors("Logical Sectors Written", 241, "Total_LBAs_Written"))
            .or_else(|| gigabytes(report, "write")),
        media_errors: health("media_errors").or_else(|| scsi_errors(report)),
        grown_defects: number(report, "/scsi_grown_defect_list"),
        critical_warning: health("critical_warning").unwrap_or(0),
        self_tests,
        test_remaining,
        has_self_tests: [
            "/ata_smart_data/capabilities/self_tests_supported",
            "/nvme_optional_admin_commands/self_test",
        ]
        .iter()
        .find_map(|path| report.pointer(path)?.as_bool()),
        test_minutes: number(report, "/ata_smart_data/self_test/polling_minutes/short").zip(
            number(report, "/ata_smart_data/self_test/polling_minutes/extended"),
        ),
        attributes,
    }
}

fn text(report: &Value, path: &str) -> Option<String> {
    let text = report.pointer(path)?.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_string())
}

fn number(report: &Value, path: &str) -> Option<u64> {
    report.pointer(path)?.as_u64()
}

fn parse_connection(report: &Value) -> Option<String> {
    let current = text(report, "/interface_speed/current/string")?;
    Some(match text(report, "/interface_speed/max/string") {
        Some(max) if max != current => format!("{current}, the drive can do {max}"),
        _ => current,
    })
}

fn list<'a>(report: &'a Value, path: &str) -> impl Iterator<Item = &'a Value> + use<'a> {
    let values = report.pointer(path).and_then(Value::as_array);
    values.into_iter().flatten()
}

fn device_statistic(report: &Value, name: &str) -> Option<u64> {
    let mut entries =
        list(report, "/ata_device_statistics/pages").flat_map(|page| list(page, "/table"));
    let entry = entries.find(|entry| entry.get("name").and_then(Value::as_str) == Some(name))?;
    entry.get("value")?.as_u64()
}

fn gigabytes(report: &Value, direction: &str) -> Option<u64> {
    let path = format!("/scsi_error_counter_log/{direction}/gigabytes_processed");
    let text = text(report, &path)?;
    let whole: u64 = text.split('.').next()?.parse().ok()?;
    Some(whole.saturating_mul(1_000_000_000))
}

fn scsi_errors(report: &Value) -> Option<u64> {
    let count = |direction: &str| {
        let path = format!("/scsi_error_counter_log/{direction}/total_uncorrected_errors");
        number(report, &path)
    };
    match (count("read"), count("write")) {
        (None, None) => None,
        (read, write) => Some(read.unwrap_or(0) + write.unwrap_or(0)),
    }
}

fn parse_attributes(report: &Value) -> Vec<Attribute> {
    let entries = list(report, "/ata_smart_attributes/table");
    entries
        .filter_map(|entry| {
            Some(Attribute {
                id: number(entry, "/id")?,
                name: text(entry, "/name")?,
                value: number(entry, "/value")?,
                worst: number(entry, "/worst")?,
                threshold: number(entry, "/thresh")?,
                raw: number(entry, "/raw/value")?,
                raw_text: text(entry, "/raw/string")?,
                failed: match entry.get("when_failed").and_then(Value::as_str) {
                    Some("now") => AttributeFailure::Now,
                    Some("past") => AttributeFailure::Past,
                    _ => AttributeFailure::Never,
                },
            })
        })
        .collect()
}

fn parse_self_tests(report: &Value) -> (Vec<SelfTestEntry>, Option<u64>) {
    let ata = ["extended", "standard"].iter().find_map(|log| {
        let path = format!("/ata_smart_self_test_log/{log}/table");
        report.pointer(&path)?.as_array()
    });
    let power_on_hours = number(report, "/power_on_time/hours");
    let ata = ata.into_iter().flatten();
    let ata = ata.filter_map(|entry| parse_ata_test(entry, power_on_hours));
    let nvme = list(report, "/nvme_self_test_log/table").filter_map(parse_nvme_test);
    let scsi = (0..20).map_while(|index| report.get(format!("scsi_self_test_{index}")));
    let is_scsi_running = scsi
        .clone()
        .any(|entry| number(entry, "/result/value") == Some(IN_PROGRESS));
    let tests = ata.chain(nvme).chain(scsi.filter_map(parse_scsi_test));

    let ata_status = number(report, "/ata_smart_data/self_test/status/value");
    let nvme_operation = number(
        report,
        "/nvme_self_test_log/current_self_test_operation/value",
    );
    let remaining = if ata_status.is_some_and(|status| status >> 4 == IN_PROGRESS) {
        let path = "/ata_smart_data/self_test/status/remaining_percent";
        Some(number(report, path).unwrap_or(0))
    } else if nvme_operation.is_some_and(|operation| operation != 0) {
        let path = "/nvme_self_test_log/current_self_test_completion_percent";
        Some(100 - number(report, path).unwrap_or(0).min(100))
    } else {
        is_scsi_running.then_some(100)
    };
    (tests.collect(), remaining)
}

// The log counts hours in 16 bits: docs/specs/SPEC-0008-disks.md
fn unwrap_hours(logged: u64, now: u64) -> u64 {
    let hours = now - now % HOURS_IN_LOG + logged;
    if hours > now {
        hours.saturating_sub(HOURS_IN_LOG).max(logged)
    } else {
        hours
    }
}

fn parse_ata_test(entry: &Value, power_on_hours: Option<u64>) -> Option<SelfTestEntry> {
    let status = number(entry, "/status/value")?;
    if status >> 4 == IN_PROGRESS {
        return None;
    }
    Some(SelfTestEntry {
        kind: text(entry, "/type/string")?,
        is_extended: number(entry, "/type/value").is_some_and(|kind| kind & 0x7f == 2),
        status: text(entry, "/status/string")?,
        passed: entry.pointer("/status/passed").and_then(Value::as_bool),
        hours: number(entry, "/lifetime_hours")
            .map(|logged| power_on_hours.map_or(logged, |now| unwrap_hours(logged, now))),
        failed_block: number(entry, "/lba"),
    })
}

fn parse_nvme_test(entry: &Value) -> Option<SelfTestEntry> {
    Some(SelfTestEntry {
        kind: text(entry, "/self_test_code/string")?,
        is_extended: number(entry, "/self_test_code/value") == Some(2),
        status: text(entry, "/self_test_result/string")?,
        passed: match number(entry, "/self_test_result/value")? {
            0 => Some(true),
            5..=7 => Some(false),
            _ => None,
        },
        hours: number(entry, "/power_on_hours"),
        failed_block: number(entry, "/lba"),
    })
}

fn parse_scsi_test(entry: &Value) -> Option<SelfTestEntry> {
    let kind = text(entry, "/code/string")?;
    Some(SelfTestEntry {
        is_extended: kind.contains("long") || kind.contains("extended"),
        kind,
        status: text(entry, "/result/string")?,
        passed: match number(entry, "/result/value")? {
            0 => Some(true),
            3..=7 => Some(false),
            IN_PROGRESS => return None,
            _ => None,
        },
        hours: number(entry, "/power_on_time/hours"),
        failed_block: number(entry, "/lba_first_failure/value"),
    })
}

#[cfg(test)]
mod tests;
