use serde_json::Value;

use super::Run;
use crate::model::Drive;

/// Adds what only `system_profiler` knows: serial numbers, firmware, TRIM.
pub fn complete_drives(drives: &mut [Drive], run: &Run) {
    if drives.iter().all(|drive| drive.is_virtual) {
        return;
    }
    let args = ["-json", "SPNVMeDataType", "SPSerialATADataType"];
    let Ok(output) = run("system_profiler", &args) else {
        return;
    };
    let Ok(report) = serde_json::from_slice::<Value>(&output) else {
        return;
    };
    let mut items = Vec::new();
    collect(&report, &mut items);
    for drive in drives {
        let item = items
            .iter()
            .find(|item| item.get("bsd_name").and_then(Value::as_str) == Some(&drive.id));
        let Some(item) = item else {
            continue;
        };
        let text = |key: &str| {
            let text = item.get(key)?.as_str()?.trim();
            (!text.is_empty()).then(|| text.to_string())
        };
        drive.model = text("device_model").or(drive.model.take());
        drive.serial = text("device_serial");
        drive.firmware = text("device_revision");
        let trim = text("spnvme_trim_support").or_else(|| text("spsata_trim_support"));
        drive.trim = trim.map(|answer| answer == "Yes");
    }
}

fn collect<'a>(value: &'a Value, items: &mut Vec<&'a Value>) {
    match value {
        Value::Array(values) => values.iter().for_each(|value| collect(value, items)),
        Value::Object(fields) => {
            if fields.contains_key("bsd_name") {
                items.push(value);
            }
            fields.values().for_each(|value| collect(value, items));
        }
        _ => {}
    }
}
