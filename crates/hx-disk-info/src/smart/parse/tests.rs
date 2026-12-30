use serde_json::json;

use super::*;

#[test]
fn an_nvme_ssd_is_read() {
    let smart = parse_smart(&json!({
        "model_name": "Samsung SSD 990 PRO 2TB",
        "nvme_version": {"string": "2.0", "value": 131_072},
        "nvme_optional_admin_commands": {"self_test": true},
        "nvme_composite_temperature_threshold": {"warning": 82, "critical": 85},
        "smart_status": {"passed": true, "nvme": {"value": 0}},
        "nvme_smart_health_information_log": {
            "critical_warning": 0, "available_spare": 99, "available_spare_threshold": 10,
            "percentage_used": 3, "data_units_read": 10, "data_units_written": 20,
            "unsafe_shutdowns": 4, "media_errors": 7
        },
        "temperature": {"current": 35},
        "power_on_time": {"hours": 12_798},
        "nvme_self_test_log": {
            "current_self_test_operation": {"value": 1, "string": "Short"},
            "current_self_test_completion_percent": 40,
            "table": [
                {"self_test_code": {"value": 2, "string": "Extended"},
                 "self_test_result": {"value": 7, "string": "Completed: failed segments"},
                 "power_on_hours": 12_000, "lba": 77},
                null,
                {"self_test_code": {"value": 1, "string": "Short"},
                 "self_test_result": {"value": 2, "string": "Aborted: Controller Reset"},
                 "power_on_hours": 11_000}
            ]
        }
    }));
    assert_eq!(smart.passed, Some(true));
    assert_eq!(smart.standard.as_deref(), Some("NVMe 2.0"));
    assert_eq!(smart.temperature_limit, Some(82));
    assert_eq!(smart.bytes_written, Some(20 * 512_000));
    assert_eq!(smart.wear_percent, Some(3));
    assert_eq!(smart.media_errors, Some(7));
    assert_eq!(smart.has_self_tests, Some(true));
    assert_eq!(smart.test_remaining, Some(60));
    let results: Vec<_> = smart.self_tests.iter().map(|test| test.passed).collect();
    assert_eq!(results, [Some(false), None]);
    assert!(smart.self_tests[0].is_extended);
    assert_eq!(smart.self_tests[0].failed_block, Some(77));
}

#[test]
fn a_sata_hdd_is_read() {
    let entry = |kind: u64, status: u64, passed: Option<bool>| {
        let mut entry = json!({
            "type": {"value": kind, "string": "Extended offline"},
            "status": {"value": status, "string": "text"},
            "lifetime_hours": 4
        });
        if let Some(passed) = passed {
            entry["status"]["passed"] = passed.into();
        }
        entry
    };
    let smart = parse_smart(&json!({
        "logical_block_size": 512,
        "rotation_rate": 5400,
        "temperature": {"current": 55, "lifetime_max": 60, "op_limit_max": 60},
        "interface_speed": {"max": {"string": "6.0 Gb/s"}, "current": {"string": "3.0 Gb/s"}},
        "smart_status": {"passed": false},
        "ata_smart_data": {
            "self_test": {
                "status": {"value": 241, "remaining_percent": 10},
                "polling_minutes": {"short": 2, "extended": 1479}
            },
            "capabilities": {"self_tests_supported": true}
        },
        "ata_smart_attributes": {"table": [
            {"id": 5, "name": "Reallocated_Sector_Ct", "value": 1, "worst": 1, "thresh": 5,
             "when_failed": "now", "raw": {"value": 2005, "string": "2005"}},
            {"id": 241, "name": "Total_LBAs_Written", "value": 99, "worst": 99, "thresh": 0,
             "when_failed": "", "raw": {"value": 1000, "string": "1000"}},
            {"id": 242, "name": "Host_Reads_32MiB", "value": 99, "worst": 99, "thresh": 0,
             "when_failed": "", "raw": {"value": 8, "string": "8"}}
        ]},
        "ata_smart_self_test_log": {"standard": {"table": [
            entry(2, 0xf1, Some(true)), entry(2, 0x79, Some(false)), entry(1, 0x10, None)
        ]}}
    }));
    assert_eq!(smart.passed, Some(false));
    assert_eq!(
        smart.connection.as_deref(),
        Some("3.0 Gb/s, the drive can do 6.0 Gb/s")
    );
    assert_eq!(smart.temperature_limit, Some(60));
    assert_eq!(smart.temperature_highest, Some(60));
    assert_eq!(smart.test_minutes, Some((2, 1479)));
    assert_eq!(smart.test_remaining, Some(10));
    assert_eq!(smart.attributes[0].failed, AttributeFailure::Now);
    assert_eq!(smart.bytes_written, Some(512_000));
    assert_eq!(smart.bytes_read, None, "the unit is not a sector");
    let results: Vec<_> = smart.self_tests.iter().map(|test| test.passed).collect();
    assert_eq!(
        results,
        [Some(false), None],
        "the running test is no result"
    );
}

#[test]
fn a_sas_hdd_is_read() {
    let smart = parse_smart(&json!({
        "scsi_version": "SPC-4",
        "revision": "MS03",
        "user_capacity": {"blocks": 1_172_123_568, "bytes": 600_127_266_816_u64},
        "scsi_grown_defect_list": 56,
        "temperature": {"current": 34, "drive_trip": 68},
        "scsi_error_counter_log": {
            "read": {"gigabytes_processed": "176987.332", "total_uncorrected_errors": 1},
            "write": {"gigabytes_processed": "86472.611", "total_uncorrected_errors": 2}
        },
        "scsi_self_test_0": {
            "code": {"string": "Background long"}, "result": {"value": 0, "string": "Completed"},
            "power_on_time": {"hours": 9}
        }
    }));
    assert_eq!(smart.firmware.as_deref(), Some("MS03"));
    assert_eq!(smart.capacity, Some(600_127_266_816));
    assert_eq!(smart.grown_defects, Some(56));
    assert_eq!(smart.media_errors, Some(3));
    assert_eq!(smart.bytes_written, Some(86_472_000_000_000));
    assert_eq!(smart.test_remaining, None);
    assert!(smart.self_tests[0].is_extended);
}

#[test]
fn a_scan_names_drives_behind_a_controller() {
    let addresses = parse_addresses(&json!({"devices": [
        {"name": "/dev/sda", "info_name": "/dev/sda", "type": "scsi", "protocol": "SCSI"},
        {"name": "/dev/bus/0", "info_name": "/dev/bus/0 [megaraid_disk_08]",
         "type": "megaraid,8", "protocol": "SCSI"}
    ]}));
    assert_eq!(addresses.len(), 2);
    assert_eq!(addresses[1].path, std::path::Path::new("/dev/bus/0"));
    assert_eq!(addresses[1].protocol.as_deref(), Some("megaraid,8"));
    assert_eq!(parse_addresses(&json!({})), []);
}

#[test]
fn a_device_without_a_sensor_has_no_temperature() {
    let smart = parse_smart(&json!({
        "scsi_version": "SPC-3",
        "temperature": {"current": 0, "drive_trip": 0}
    }));
    assert_eq!(smart.temperature, None);
    assert_eq!(smart.temperature_limit, None);
}

#[test]
fn a_refusal_names_its_reason() {
    let refused = json!({"smartctl": {"messages": [
        {"string": "/dev/vda: Unable to detect device type", "severity": "error"}
    ]}});
    assert_eq!(
        error_message(&refused),
        "/dev/vda: Unable to detect device type"
    );
    let printed = json!({"smartctl": {"output": ["Can't start self-test", ""]}});
    assert_eq!(error_message(&printed), "Can't start self-test");
    assert_eq!(error_message(&json!({})), "smartctl gave no reason");
}

#[test]
fn hours_that_overflowed_in_the_log_are_restored() {
    assert_eq!(unwrap_hours(4, 65_592), 65_540);
    assert_eq!(unwrap_hours(65_530, 65_592), 65_530);
    assert_eq!(unwrap_hours(12_000, 12_345), 12_000);
    assert_eq!(unwrap_hours(12_346, 12_345), 12_346);
}
