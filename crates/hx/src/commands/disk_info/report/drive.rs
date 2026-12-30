use hx_disk_info::smart::{Attribute, SelfTestEntry, Smart};
use hx_disk_info::verdict::attribute_verdict;
use hx_disk_info::{Drive, Inspection, Medium, RaidRole};
use serde::Serialize;

use super::results::result_name;
use super::{path_text, verdict_name};

#[derive(Debug, Serialize)]
pub struct DriveEntry {
    pub id: String,
    pub path: String,
    pub size: Option<u64>,
    #[serde(rename = "virtual")]
    pub is_virtual: bool,
    pub raid: Option<RaidEntry>,
    pub medium: Option<&'static str>,
    pub model: Option<String>,
    pub family: Option<String>,
    pub serial: Option<String>,
    pub firmware: Option<String>,
    pub wwn: Option<String>,
    pub form_factor: Option<String>,
    pub bus: Option<String>,
    pub connection: Option<String>,
    pub standard: Option<String>,
    pub rotation_rpm: Option<u64>,
    pub logical_sector: Option<u64>,
    pub physical_sector: Option<u64>,
    pub partition_table: Option<String>,
    pub removable: bool,
    pub trim: Option<bool>,
    pub write_cache: Option<String>,
    pub scheduler: Option<String>,
    pub since_boot: Option<ActivityEntry>,
    pub temperature: Option<i64>,
    pub health: Option<HealthEntry>,
    pub health_error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RaidEntry {
    pub role: &'static str,
    pub controller: u32,
}

#[derive(Debug, Serialize)]
pub struct ActivityEntry {
    pub bytes_read: u64,
    pub bytes_written: u64,
    pub busy_millis: u64,
}

#[derive(Debug, Serialize)]
pub struct HealthEntry {
    pub passed: Option<bool>,
    pub temperature_limit: Option<i64>,
    pub temperature_highest: Option<i64>,
    pub power_on_hours: Option<u64>,
    pub power_cycles: Option<u64>,
    pub unsafe_shutdowns: Option<u64>,
    pub wear_percent: Option<u64>,
    pub spare_percent: Option<u64>,
    pub spare_threshold: Option<u64>,
    pub bytes_read: Option<u64>,
    pub bytes_written: Option<u64>,
    pub media_errors: Option<u64>,
    pub grown_defects: Option<u64>,
    pub attributes: Vec<AttributeEntry>,
    pub self_tests: Vec<LoggedTestEntry>,
}

#[derive(Debug, Serialize)]
pub struct AttributeEntry {
    pub id: u64,
    pub name: String,
    pub value: u64,
    pub worst: u64,
    pub threshold: u64,
    pub raw: u64,
    pub raw_text: String,
    pub verdict: &'static str,
}

#[derive(Debug, Serialize)]
pub struct LoggedTestEntry {
    pub name: String,
    pub extended: bool,
    pub result: &'static str,
    pub status: String,
    pub hours: Option<u64>,
    pub failed_block: Option<u64>,
}

impl DriveEntry {
    pub fn new(drive: &Drive, inspection: &Inspection) -> Self {
        let none = Smart::default();
        let smart = drive.smart.as_ref().unwrap_or(&none);
        let prefer = |first: &Option<String>, second: &Option<String>| {
            first.as_ref().or(second.as_ref()).cloned()
        };
        let answer = inspection.smart.iter().find(|(id, _)| *id == drive.id);
        let rotation = smart.rotation_rpm.or(drive.rotation_rpm);
        Self {
            id: drive.id.clone(),
            path: path_text(&drive.path),
            size: drive.size,
            is_virtual: drive.is_virtual,
            raid: drive.raid.map(raid_entry),
            medium: drive.medium.map(|medium| match medium {
                Medium::Hdd => "hdd",
                Medium::Ssd => "ssd",
                Medium::Flash => "flash",
                Medium::SdCard => "sd_card",
            }),
            model: prefer(&smart.model, &drive.model),
            family: smart.family.clone(),
            serial: prefer(&smart.serial, &drive.serial),
            firmware: prefer(&smart.firmware, &drive.firmware),
            wwn: drive.wwn.clone(),
            form_factor: smart.form_factor.clone(),
            bus: drive.bus.clone(),
            connection: prefer(&drive.connection, &smart.connection),
            standard: smart.standard.clone(),
            rotation_rpm: rotation.filter(|rpm| *rpm > 0),
            logical_sector: drive.logical_sector,
            physical_sector: drive.physical_sector,
            partition_table: drive.partition_table.clone(),
            removable: drive.removable,
            trim: drive.trim,
            write_cache: drive.write_cache.clone(),
            scheduler: drive.scheduler.clone(),
            since_boot: drive.activity.map(|activity| ActivityEntry {
                bytes_read: activity.read,
                bytes_written: activity.written,
                busy_millis: activity.busy_millis,
            }),
            temperature: smart.temperature.or(drive.temperature),
            health: drive.smart.as_ref().map(health_entry),
            health_error: answer.and_then(|(_, smart)| smart.as_ref().err().cloned()),
        }
    }
}

fn raid_entry(role: RaidRole) -> RaidEntry {
    let (role, controller) = match role {
        RaidRole::Array(id) => ("array", id),
        RaidRole::Physical(id) => ("physical", id),
    };
    RaidEntry { role, controller }
}

fn health_entry(smart: &Smart) -> HealthEntry {
    HealthEntry {
        passed: smart.passed,
        temperature_limit: smart.temperature_limit,
        temperature_highest: smart.temperature_highest,
        power_on_hours: smart.power_on_hours,
        power_cycles: smart.power_cycles,
        unsafe_shutdowns: smart.unsafe_shutdowns,
        wear_percent: smart.wear_percent,
        spare_percent: smart.spare_percent,
        spare_threshold: smart.spare_threshold,
        bytes_read: smart.bytes_read,
        bytes_written: smart.bytes_written,
        media_errors: smart.media_errors,
        grown_defects: smart.grown_defects,
        attributes: smart.attributes.iter().map(attribute_entry).collect(),
        self_tests: smart.self_tests.iter().map(logged_test).collect(),
    }
}

fn attribute_entry(attribute: &Attribute) -> AttributeEntry {
    AttributeEntry {
        id: attribute.id,
        name: attribute.name.clone(),
        value: attribute.value,
        worst: attribute.worst,
        threshold: attribute.threshold,
        raw: attribute.raw,
        raw_text: attribute.raw_text.clone(),
        verdict: verdict_name(attribute_verdict(attribute)),
    }
}

fn logged_test(test: &SelfTestEntry) -> LoggedTestEntry {
    LoggedTestEntry {
        name: test.kind.clone(),
        extended: test.is_extended,
        result: result_name(test.passed),
        status: test.status.clone(),
        hours: test.hours,
        failed_block: test.failed_block,
    }
}
