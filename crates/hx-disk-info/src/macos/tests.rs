use super::*;

fn plist(body: &str) -> Vec<u8> {
    format!("<?xml version=\"1.0\"?><plist version=\"1.0\"><dict>{body}</dict></plist>")
        .into_bytes()
}

fn field(key: &str, value: &str) -> String {
    format!("<key>{key}</key><string>{value}</string>")
}

fn list() -> Vec<u8> {
    let part = |id: &str| format!("<dict>{}</dict>", field("DeviceIdentifier", id));
    let snapshot = format!(
        "<dict>{}<key>MountedSnapshots</key><array><dict>{}</dict></array></dict>",
        field("DeviceIdentifier", "disk3s1"),
        field("SnapshotBSD", "/dev/disk3s1s1")
    );
    plist(&format!(
        "<key>AllDisksAndPartitions</key><array>\
         <dict>{}<key>Partitions</key><array>{}{}</array></dict>\
         <dict>{}<key>APFSPhysicalStores</key><array>{}</array>\
         <key>APFSVolumes</key><array>{snapshot}{}</array></dict></array>",
        field("DeviceIdentifier", "disk0"),
        part("disk0s1"),
        part("disk0s2"),
        field("DeviceIdentifier", "disk3"),
        part("disk0s2"),
        part("disk3s5"),
    ))
}

#[expect(clippy::unnecessary_wraps, reason = "it stands in for a program")]
fn fake_run(program: &str, args: &[&str]) -> io::Result<Vec<u8>> {
    if program == "system_profiler" {
        return Ok(br#"{"SPNVMeDataType":[{"_items":[{"bsd_name":"disk0",
            "device_model":"APPLE SSD AP1024Z","device_serial":"0ba01",
            "device_revision":"1234.5","spnvme_trim_support":"Yes"}]}]}"#
            .to_vec());
    }
    let whole = "<key>WholeDisk</key><true/><key>Size</key><integer>1000555581440</integer>";
    Ok(match args {
        ["list", "-plist"] => list(),
        ["info", "-plist", "disk0"] => plist(&format!(
            "{whole}<key>SolidState</key><true/>{}{}{}{}\
             <key>WritableMedia</key><true/><key>WritableVolume</key><false/>\
             <key>SMARTDeviceSpecificKeysMayVaryNotGuaranteed</key><dict>\
             <key>TEMPERATURE</key><integer>309</integer>\
             <key>PERCENTAGE_USED</key><integer>3</integer>\
             <key>DATA_UNITS_WRITTEN_0</key><integer>1000</integer></dict>",
            field("BusProtocol", "Apple Fabric"),
            field("VirtualOrPhysical", "Physical"),
            field("Content", "GUID_partition_scheme"),
            field("SMARTStatus", "Verified"),
        )),
        ["info", "-plist", "disk3"] => plist(whole),
        ["info", "-plist", "disk3s1s1"] => plist(&format!(
            "{}{}{}<key>FileVault</key><true/>\
             <key>WritableMedia</key><true/><key>WritableVolume</key><false/>",
            field("FilesystemType", "apfs"),
            field("MountPoint", "/"),
            field("VolumeName", "Macintosh HD"),
        )),
        _ => plist(""),
    })
}

#[test]
fn a_volume_leads_through_its_container_to_the_drive() {
    let info = read_disk("disk3s1s1", &fake_run).unwrap();
    let layers: Vec<(&str, LayerKind)> = info
        .layers
        .iter()
        .map(|layer| (layer.id.as_str(), layer.kind))
        .collect();
    assert_eq!(
        layers,
        [
            ("disk0", LayerKind::Drive),
            ("disk0s2", LayerKind::Partition),
            ("disk3", LayerKind::Container),
            ("disk3s1", LayerKind::Volume),
            ("disk3s1s1", LayerKind::Volume),
        ]
    );
    let volume = info.selected_layer().unwrap();
    assert_eq!(volume.detail.as_deref(), Some("encrypted"));
    assert!(volume.read_only);

    let drive = &info.drives[0];
    assert_eq!(drive.model.as_deref(), Some("APPLE SSD AP1024Z"));
    assert_eq!(drive.serial.as_deref(), Some("0ba01"));
    assert_eq!(drive.medium, Some(Medium::Ssd));
    assert_eq!(drive.partition_table.as_deref(), Some("gpt"));
    assert_eq!(drive.trim, Some(true));
    let smart = drive.smart.as_ref().unwrap();
    assert_eq!(smart.passed, Some(true));
    assert_eq!(smart.temperature, Some(36));
    assert_eq!(smart.wear_percent, Some(3));
    assert_eq!(smart.bytes_written, Some(512_000_000));
}

#[test]
fn only_a_locked_drive_or_a_volume_mounted_so_is_read_only() {
    let is_read_only = |body: &str| {
        let info = Value::from_reader(io::Cursor::new(plist(body))).unwrap();
        let info = info.into_dictionary().unwrap();
        read_layer("disk4", Vec::new(), &info, &Dictionary::new()).read_only
    };
    let unmounted = "<key>WritableVolume</key><false/>";
    let mounted = field("MountPoint", "/nonexistent") + unmounted;
    assert!(!is_read_only(&format!(
        "<key>WritableMedia</key><true/>{unmounted}"
    )));
    assert!(is_read_only(&format!(
        "<key>WritableMedia</key><true/>{mounted}"
    )));
    assert!(is_read_only("<key>WritableMedia</key><false/>"));
}

#[test]
fn a_container_is_not_listed_as_a_drive() {
    let drives = list_drives(&fake_run).unwrap();
    assert_eq!(drives.len(), 1);
    assert_eq!(drives[0].path, Path::new("/dev/disk0"));
    assert_eq!(drives[0].model.as_deref(), Some("APPLE SSD AP1024Z"));
}

#[test]
fn a_card_in_the_slot_of_a_mac_is_an_sd_card() {
    let read = |bus: &str| {
        let run = |program: &str, args: &[&str]| match args {
            ["info", "-plist", "disk0"] => Ok(plist(&format!(
                "<key>WholeDisk</key><true/><key>RemovableMedia</key><true/>{}{}{}",
                field("BusProtocol", bus),
                field("MediaName", "Built In SDXC Reader"),
                field("SMARTStatus", "Not Supported"),
            ))),
            _ => fake_run(program, args),
        };
        read_disk("disk0", &run).unwrap().drives.remove(0)
    };
    assert_eq!(read("USB").medium, Some(Medium::Flash));
    let drive = read("Secure Digital");
    assert_eq!(drive.medium, Some(Medium::SdCard));
    assert!(drive.removable && !drive.supports_smart());
    assert_eq!(drive.smart, None);
}

#[test]
fn a_disk_that_is_not_listed_still_has_its_parent() {
    let run = |program: &str, args: &[&str]| match args {
        ["info", "-plist", "disk3s9"] => Ok(plist(&field("ParentWholeDisk", "disk3"))),
        _ => fake_run(program, args),
    };
    let info = read_disk("disk3s9", &run).unwrap();
    assert_eq!(info.layers.len(), 4);
    assert_eq!(info.layers[3].parents, ["disk3"]);
}

#[test]
fn only_disks_in_dev_have_an_id() {
    let id = |path: &str| disk_id(Path::new(path));
    assert_eq!(id("/dev/disk3s1").as_deref(), Some("disk3s1"));
    assert_eq!(id("/dev/rdisk0").as_deref(), Some("disk0"));
    assert_eq!(id("/dev/null"), None);
    assert_eq!(id("/dev/diskarbitration"), None);
    assert_eq!(id("/tmp/disk3"), None);
}
