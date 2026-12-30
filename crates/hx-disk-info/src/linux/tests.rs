use std::io;
use std::os::unix::fs::symlink;

use tempfile::TempDir;

use super::*;
use crate::model::{Medium, RaidRole};

struct FakeSystem(TempDir);

impl FakeSystem {
    fn new() -> io::Result<Self> {
        let system = Self(tempfile::tempdir()?);
        for dir in ["sys/class/block", "sys/dev/block", "udev"] {
            fs::create_dir_all(system.path(dir))?;
        }
        fs::write(system.path("mountinfo"), "")?;
        Ok(system)
    }

    fn path(&self, path: &str) -> PathBuf {
        self.0.path().join(path)
    }

    fn write(&self, path: &str, text: &str) -> io::Result<()> {
        let path = self.path(path);
        fs::create_dir_all(path.parent().ok_or(io::ErrorKind::NotFound)?)?;
        fs::write(path, format!("{text}\n"))
    }

    fn add(&self, dir: &str, number: &str, files: &[(&str, &str)]) -> io::Result<()> {
        let dir = format!("sys/devices/{dir}");
        self.write(&format!("{dir}/dev"), number)?;
        for (file, text) in files {
            self.write(&format!("{dir}/{file}"), text)?;
        }
        let id = file_name(Path::new(&dir)).ok_or(io::ErrorKind::NotFound)?;
        symlink(self.path(&dir), self.path("sys/class/block").join(id))?;
        symlink(self.path(&dir), self.path("sys/dev/block").join(number))
    }

    fn read(&self, major: u32, minor: u32) -> Result<DiskInfo, ReadError> {
        let linux = Linux {
            sys: self.path("sys"),
            udev: self.path("udev"),
            mountinfo: self.path("mountinfo"),
        };
        linux.read_disk(major, minor)
    }
}

const HDD: &str = "pci0000:00/0000:00:17.0/ata3/host2/target2:0:0/2:0:0:0/block/sda";
const NVME: &str = "pci0000:00/0000:01:00.0/nvme/nvme0/nvme0n1";

fn names(info: &DiskInfo) -> Vec<&str> {
    info.layers
        .iter()
        .map(|layer| layer.name.as_str())
        .collect()
}

#[test]
fn a_volume_leads_through_its_layers_to_an_ssd() {
    let system = FakeSystem::new().unwrap();
    let drive = [
        ("size", "3907029168"),
        ("queue/rotational", "0"),
        ("queue/logical_block_size", "512"),
        ("queue/scheduler", "[none] mq-deadline"),
        ("queue/discard_max_bytes", "2199023255040"),
        ("stat", "10 0 2048 5 20 0 4096 9 0 1500 14"),
    ];
    system.add(NVME, "259:0", &drive).unwrap();
    let partition = [("size", "3905000000"), ("partition", "3")];
    let dir = format!("{NVME}/nvme0n1p3");
    system.add(&dir, "259:3", &partition).unwrap();
    let crypt = [
        ("dm/name", "luks"),
        ("dm/uuid", "CRYPT-LUKS2-0123-luks"),
        ("slaves/nvme0n1p3/x", ""),
    ];
    system.add("virtual/block/dm-0", "252:0", &crypt).unwrap();
    let root = [
        ("dm/name", "my--vg-root"),
        ("dm/uuid", "LVM-abc"),
        ("size", "2048"),
        ("slaves/dm-0/x", ""),
    ];
    system.add("virtual/block/dm-1", "252:1", &root).unwrap();
    let controller = "sys/devices/pci0000:00/0000:01:00.0/nvme/nvme0";
    for (file, text) in [
        ("model", "Samsung SSD 990 PRO 2TB       "),
        ("firmware_rev", "4B2QJXD7"),
        ("hwmon1/temp1_input", "41850"),
    ] {
        system.write(&format!("{controller}/{file}"), text).unwrap();
    }
    let pci = system.path("sys/devices/pci0000:00/0000:01:00.0");
    symlink(&pci, system.path(controller).join("device")).unwrap();
    for (file, text) in [
        ("current_link_speed", "8.0 GT/s PCIe"),
        ("current_link_width", "4"),
        ("max_link_speed", "16.0 GT/s PCIe"),
        ("max_link_width", "4"),
    ] {
        fs::write(pci.join(file), text).unwrap();
    }
    let nvme = system.path(&format!("sys/devices/{NVME}"));
    symlink(system.path(controller), nvme.join("device")).unwrap();
    system
        .write("udev/b252:1", "S:x\nE:ID_FS_TYPE=ext4\nE:ID_FS_LABEL=root")
        .unwrap();
    system.write("sys/fs/ext4/dm-1/errors_count", "2").unwrap();

    let info = system.read(252, 1).unwrap();
    assert_eq!(
        names(&info),
        ["nvme0n1", "nvme0n1p3", "luks", "my--vg-root"]
    );
    let selected = info.selected_layer().unwrap();
    assert_eq!(selected.path, Path::new("/dev/mapper/my--vg-root"));
    assert_eq!(selected.kind, LayerKind::Lvm);
    assert_eq!(selected.size, Some(1024 * 1024));
    let filesystem = selected.filesystem.as_ref().unwrap();
    assert_eq!(filesystem.label.as_deref(), Some("root"));
    assert_eq!(filesystem.errors, Some(2));
    assert_eq!(info.layers[2].detail.as_deref(), Some("LUKS2"));

    let [drive] = &info.drives[..] else {
        panic!("one drive expected");
    };
    assert_eq!(drive.medium, Some(Medium::Ssd));
    assert_eq!(drive.model.as_deref(), Some("Samsung SSD 990 PRO 2TB"));
    assert_eq!(drive.bus.as_deref(), Some("NVMe"));
    assert_eq!(
        drive.connection.as_deref(),
        Some("PCIe 3.0 x4, the drive can do PCIe 4.0 x4")
    );
    assert_eq!(drive.temperature, Some(41));
    assert_eq!(drive.scheduler.as_deref(), Some("none"));
    assert_eq!(drive.activity.unwrap().written, 4096 * 512);
}

#[test]
fn an_hdd_is_recognised_and_shows_what_is_on_it() {
    let system = FakeSystem::new().unwrap();
    let drive = [
        ("queue/rotational", "1"),
        ("device/model", "WDC WD140EDFZ-11"),
        ("device/vendor", "ATA     "),
    ];
    system.add(HDD, "8:0", &drive).unwrap();
    let dir = format!("{HDD}/sda1");
    system.add(&dir, "8:1", &[("partition", "1")]).unwrap();
    let array = [
        ("md/level", "raid1"),
        ("md/raid_disks", "2"),
        ("md/degraded", "1"),
        ("md/sync_action", "recover"),
        ("slaves/sda1/x", ""),
        ("slaves/sdb1/x", ""),
    ];
    system.add("virtual/block/md0", "9:0", &array).unwrap();
    system
        .write("udev/b8:0", "E:ID_ATA_ROTATION_RATE_RPM=5400")
        .unwrap();
    system
        .write("sys/class/ata_link/link3/sata_spd", "6.0 Gbps")
        .unwrap();

    let info = system.read(8, 0).unwrap();
    assert_eq!(names(&info), ["sda", "sda1", "md0"]);
    assert_eq!(info.layers[2].parents, ["sda1"]);
    assert!(info.layers[2].degraded);
    assert_eq!(
        info.layers[2].detail.as_deref(),
        Some("raid1 of 2 drives, recover is running")
    );
    let drive = &info.drives[0];
    assert_eq!(drive.medium, Some(Medium::Hdd));
    assert_eq!(drive.model.as_deref(), Some("WDC WD140EDFZ-11"));
    assert_eq!(drive.rotation_rpm, Some(5400));
    assert_eq!(drive.connection.as_deref(), Some("6.0 Gb/s"));
}

#[test]
fn a_volume_names_the_drives_it_cannot_do_without() {
    let system = FakeSystem::new().unwrap();
    let bus = "pci0000:00/0000:00:17.0";
    for (drive, number) in [("sda", 0), ("sdb", 1)] {
        let dir = format!("{bus}/{drive}");
        system.add(&dir, &format!("8:{number}"), &[]).unwrap();
    }
    let volume = |name, below: [&'static str; 2]| {
        [
            ("dm/name", name),
            ("dm/uuid", "LVM-abc"),
            (below[0], ""),
            (below[1], ""),
        ]
    };
    let drives = ["slaves/sda/x", "slaves/sdb/x"];
    let needed = |minor: u32, files: &[(&str, &str)]| {
        let dir = format!("virtual/block/dm-{minor}");
        system.add(&dir, &format!("252:{minor}"), files).unwrap();
        let info = system.read(252, minor).unwrap();
        info.selected_layer().unwrap().needed_drives.clone()
    };
    assert_eq!(needed(0, &volume("vg-root", drives)), ["sda", "sdb"]);
    assert_eq!(
        needed(1, &volume("vg-pvmove0", drives)),
        Vec::<String>::new()
    );
    let half = |name, drive| [("dm/name", name), ("dm/uuid", "LVM-abc"), (drive, "")];
    assert_eq!(needed(2, &half("vg-safe_rimage_0", drives[0])), ["sda"]);
    assert_eq!(needed(3, &half("vg-safe_rimage_1", drives[1])), ["sdb"]);
    let halves = [
        ("slaves/dm-2/dm/name", "vg-safe_rimage_0"),
        ("slaves/dm-3/dm/name", "vg-safe_rimage_1"),
        ("dm/name", "vg-safe"),
        ("dm/uuid", "LVM-abc"),
    ];
    assert_eq!(needed(4, &halves), Vec::<String>::new());

    let info = system.read(8, 0).unwrap();
    let mut on_top = info.layers.iter().filter(|layer| layer.name == "vg-root");
    let root = on_top.next().unwrap();
    assert_eq!(root.parents, ["sda"]);
    assert_eq!(root.needed_drives, ["sda", "sdb"]);
}

#[test]
fn an_array_survives_what_its_level_allows() {
    let system = FakeSystem::new().unwrap();
    for (drive, number) in [("sda", 0), ("sdb", 1), ("sdc", 2)] {
        system.add(drive, &format!("8:{number}"), &[]).unwrap();
    }
    for (minor, (level, count)) in [
        ("raid0", 3),
        ("linear", 3),
        ("raid1", 0),
        ("raid5", 0),
        ("raid6", 0),
        ("raid10", 0),
        ("container", 0),
    ]
    .into_iter()
    .enumerate()
    {
        let files = [
            ("md/level", level),
            ("md/raid_disks", "3"),
            ("slaves/sda/x", ""),
            ("slaves/sdb/x", ""),
            ("slaves/sdc/x", ""),
        ];
        let minor = u32::try_from(minor).unwrap();
        let dir = format!("virtual/block/md{minor}");
        system.add(&dir, &format!("9:{minor}"), &files).unwrap();
        let info = system.read(9, minor).unwrap();
        let needed = &info.selected_layer().unwrap().needed_drives;
        assert_eq!(needed.len(), count, "{level}");
    }
}

#[test]
fn only_real_drives_are_listed() {
    let system = FakeSystem::new().unwrap();
    let size = [("size", "100")];
    system.add(HDD, "8:0", &size).unwrap();
    let partition = [("size", "50"), ("partition", "1")];
    system
        .add(&format!("{HDD}/sda1"), "8:1", &partition)
        .unwrap();
    system.add(NVME, "259:0", &size).unwrap();
    let hidden = [("size", "100"), ("hidden", "1")];
    let path = "pci0000:00/0000:01:00.0/nvme/nvme0/nvme0c0n1";
    system.add(path, "259:1", &hidden).unwrap();
    system.add("virtual/block/loop0", "7:0", &size).unwrap();
    let empty = "pci0000:00/0000:00:14.0/usb1/1-2/1-2:1.0/host4/block/sdb";
    system.add(empty, "8:16", &[("size", "0")]).unwrap();
    let linux = Linux {
        sys: system.path("sys"),
        udev: system.path("udev"),
        mountinfo: system.path("mountinfo"),
    };
    let drives = linux.list_drives();
    let ids: Vec<&str> = drives.iter().map(|drive| drive.id.as_str()).collect();
    assert_eq!(ids, ["nvme0n1", "sda"]);
}

#[test]
fn an_array_of_a_raid_controller_is_told_from_a_drive_it_passes_through() {
    let system = FakeSystem::new().unwrap();
    let bus = "pci0000:00/0000:02:00.0/host0";
    let files = [
        ("queue/rotational", "1"),
        ("device/vendor", "AVAGO"),
        ("device/model", "AsustekPIKE3108"),
    ];
    let array = format!("{bus}/target0:2:0/0:2:0:0/block/sda");
    system.add(&array, "8:0", &files).unwrap();
    let passed = format!("{bus}/target0:0:9/0:0:9:0/block/sdb");
    system.add(&passed, "8:16", &files).unwrap();
    let driver = "sys/class/scsi_host/host0/proc_name";
    system.write(driver, "megaraid_sas").unwrap();

    let array = &system.read(8, 0).unwrap().drives[0];
    assert_eq!(array.raid, Some(RaidRole::Array(0)));
    assert_eq!(array.medium, None);
    assert_eq!(array.model.as_deref(), Some("AVAGO AsustekPIKE3108"));
    let passed = &system.read(8, 16).unwrap().drives[0];
    assert_eq!(passed.raid, None);
    assert_eq!(passed.medium, Some(Medium::Hdd));

    system.write(driver, "mpt3sas").unwrap();
    assert_eq!(system.read(8, 0).unwrap().drives[0].raid, None);
}

#[test]
fn a_drive_of_a_virtual_machine_is_neither_hdd_nor_ssd() {
    let system = FakeSystem::new().unwrap();
    let dir = "pci0000:00/0000:00:06.0/virtio2/block/vda";
    let files = [("queue/rotational", "1"), ("device/vendor", "0x1af4")];
    system.add(dir, "253:0", &files).unwrap();
    let info = system.read(253, 0).unwrap();
    assert!(info.drives[0].is_virtual);
    assert_eq!(info.drives[0].medium, None);
    assert_eq!(info.drives[0].model, None);
}

#[test]
fn an_sd_card_is_told_from_soldered_flash_memory() {
    let system = FakeSystem::new().unwrap();
    let bus = "platform/soc/fe340000.mmc/mmc_host";
    let files = |kind, name| {
        [
            ("queue/rotational", "0"),
            ("device/type", kind),
            ("device/name", name),
        ]
    };
    let card = format!("{bus}/mmc0/mmc0:aaaa/block/mmcblk0");
    system.add(&card, "179:0", &files("SD", "SC128")).unwrap();
    let soldered = format!("{bus}/mmc1/mmc1:0001/block/mmcblk1");
    system
        .add(&soldered, "179:8", &files("MMC", "DG4032"))
        .unwrap();
    let card = &system.read(179, 0).unwrap().drives[0];
    assert_eq!(card.medium, Some(Medium::SdCard));
    assert_eq!(card.model.as_deref(), Some("SC128"));
    let soldered = &system.read(179, 8).unwrap().drives[0];
    assert_eq!(soldered.medium, Some(Medium::Ssd));
}

#[test]
fn a_usb_drive_is_an_hdd_only_when_its_rotation_is_known() {
    let system = FakeSystem::new().unwrap();
    let medium = |minor: u32, removable, rotational| {
        let port = format!("pci0000:00/0000:00:14.0/usb1/1-{minor}/host{minor}");
        let dir = format!("{port}/target{minor}:0:0/{minor}:0:0:0/block/sd{minor}");
        let files = [("removable", removable), ("queue/rotational", rotational)];
        system.add(&dir, &format!("8:{minor}"), &files).unwrap();
        system.read(8, minor).unwrap().drives[0].medium
    };
    assert_eq!(medium(1, "1", "1"), Some(Medium::Flash));
    assert_eq!(medium(2, "0", "1"), None);
    assert_eq!(medium(3, "0", "0"), Some(Medium::Ssd));
    system
        .write("udev/b8:4", "E:ID_ATA_ROTATION_RATE_RPM=5400")
        .unwrap();
    assert_eq!(medium(4, "0", "1"), Some(Medium::Hdd));
}

#[test]
fn a_device_the_system_does_not_know_is_an_error() {
    let system = FakeSystem::new().unwrap();
    let error = system.read(8, 0).unwrap_err();
    assert_eq!(error.to_string(), "the system does not know the device 8:0");
}
