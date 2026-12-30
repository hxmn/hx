use std::fs;
use std::path::{Path, PathBuf};

use super::udev::Properties;
use super::{Linux, SECTOR, entries, file_name, number, text};
use crate::model::{Activity, Drive, Medium, RaidRole};

const VIRTUAL_NAMES: &[&str] = &["QEMU", "VBOX", "VMware", "Virtual", "Msft", "Xen"];
// How this driver numbers its arrays: docs/specs/SPEC-0008-disks.md
const MEGARAID_DRIVER: &str = "megaraid_sas";
const FIRST_ARRAY_CHANNEL: u32 = 2;
const PCIE_GENERATIONS: &[(&str, &str)] = &[
    ("2.5", "1.0"),
    ("5.0", "2.0"),
    ("8.0", "3.0"),
    ("16.0", "4.0"),
    ("32.0", "5.0"),
    ("64.0", "6.0"),
];

impl Linux {
    pub(super) fn read_drive(&self, id: &str, dir: &Path, properties: &Properties) -> Drive {
        let device = dir.join("device");
        let model = text(&device, "model")
            .or_else(|| text(&device, "name"))
            .or_else(|| properties.text("ID_MODEL"));
        let vendor = text(&device, "vendor").filter(|vendor| is_vendor_name(vendor));
        let bus = bus_name(dir);
        let is_virtual = match bus {
            None | Some("virtio" | "Xen") => true,
            Some(_) => {
                let mut names = model.iter().chain(&vendor);
                names.any(|name| VIRTUAL_NAMES.iter().any(|word| name.contains(word)))
            }
        };
        let controller = self.read_array_controller(dir);
        let is_removable = number(dir, "removable") == Some(1);
        let rotation_rpm = properties
            .number("ID_ATA_ROTATION_RATE_RPM")
            .filter(|rpm| *rpm > 0);
        let medium = match number(dir, "queue/rotational") {
            _ if is_virtual || controller.is_some() => None,
            _ if is_sd_card(bus, &device) => Some(Medium::SdCard),
            _ if bus == Some("USB") && is_removable => Some(Medium::Flash),
            Some(0) => Some(Medium::Ssd),
            // The system says so of any USB drive: docs/specs/SPEC-0008-disks.md
            Some(_) if bus == Some("USB") && rotation_rpm.is_none() => None,
            Some(_) => Some(Medium::Hdd),
            None => None,
        };
        Drive {
            id: id.to_string(),
            path: Path::new("/dev").join(id.replace('!', "/")),
            size: number(dir, "size").map(|sectors| sectors * SECTOR),
            medium,
            raid: controller.map(RaidRole::Array),
            is_virtual,
            model: match (vendor, model) {
                (Some(vendor), Some(model)) => Some(format!("{vendor} {model}")),
                (vendor, model) => model.or(vendor),
            },
            serial: text(&device, "serial")
                .or_else(|| text(dir, "serial"))
                .or_else(|| properties.text("ID_SERIAL_SHORT")),
            firmware: text(&device, "firmware_rev")
                .or_else(|| text(&device, "rev"))
                .or_else(|| properties.text("ID_REVISION")),
            wwn: text(dir, "wwid")
                .or_else(|| text(&device, "wwid"))
                .or_else(|| properties.text("ID_WWN")),
            connection: self.read_connection(bus, dir),
            bus: bus.map(String::from),
            rotation_rpm,
            logical_sector: number(dir, "queue/logical_block_size"),
            physical_sector: number(dir, "queue/physical_block_size"),
            partition_table: properties.text("ID_PART_TABLE_TYPE"),
            removable: is_removable,
            trim: number(dir, "queue/discard_max_bytes").map(|bytes| bytes > 0),
            write_cache: text(dir, "queue/write_cache"),
            scheduler: text(dir, "queue/scheduler").and_then(|line| chosen(&line)),
            temperature: read_temperature(&device),
            activity: read_activity(dir),
            smart: None,
        }
    }

    fn read_array_controller(&self, dir: &Path) -> Option<u32> {
        let (host, channel) = dir.ancestors().filter_map(file_name).find_map(|name| {
            let numbers: Result<Vec<u32>, _> = name.split(':').map(str::parse).collect();
            match numbers.ok()?[..] {
                [host, channel, _, _] => Some((host, channel)),
                _ => None,
            }
        })?;
        let host_dir = self.sys.join(format!("class/scsi_host/host{host}"));
        let driver = text(&host_dir, "proc_name")?;
        (driver == MEGARAID_DRIVER && channel >= FIRST_ARRAY_CHANNEL).then_some(host)
    }

    fn read_connection(&self, bus: Option<&str>, dir: &Path) -> Option<String> {
        match bus? {
            "NVMe" => pcie_link(&fs::canonicalize(dir.join("device/device")).ok()?),
            "SATA" => {
                let port = dir.iter().filter_map(|part| part.to_str());
                let mut port = port.filter_map(|part| part.strip_prefix("ata"));
                let port = port.next_back()?;
                let link = self.sys.join(format!("class/ata_link/link{port}"));
                text(&link, "sata_spd").map(|speed| speed.replace("Gbps", "Gb/s"))
            }
            "USB" => {
                let megabits = dir.ancestors().find_map(|dir| number(dir, "speed"))?;
                Some(match megabits {
                    1000.. => format!("{} Gb/s", megabits / 1000),
                    _ => format!("{megabits} Mb/s"),
                })
            }
            _ => None,
        }
    }
}

fn is_vendor_name(vendor: &str) -> bool {
    // SATA drives have no vendor, virtio has a number: docs/specs/SPEC-0008-disks.md
    vendor != "ATA" && !vendor.starts_with("0x")
}

fn is_sd_card(bus: Option<&str>, device: &Path) -> bool {
    // Soldered eMMC is on the same bus and says MMC: docs/specs/SPEC-0008-disks.md
    bus == Some("MMC") && text(device, "type").is_some_and(|kind| kind.starts_with("SD"))
}

fn bus_name(dir: &Path) -> Option<&'static str> {
    let parts: Vec<String> = dir.ancestors().filter_map(file_name).collect();
    let has = |prefix: &str| {
        parts.iter().any(|part| {
            let rest = part.strip_prefix(prefix);
            rest.is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        })
    };
    if parts.iter().any(|part| part == "virtual") && !has("nvme") {
        None
    } else if has("nvme") {
        Some("NVMe")
    } else if has("usb") {
        Some("USB")
    } else if has("virtio") {
        Some("virtio")
    } else if has("ata") {
        Some("SATA")
    } else if has("mmc") {
        Some("MMC")
    } else if parts.iter().any(|part| part.starts_with("vbd-")) {
        Some("Xen")
    } else if parts.iter().any(|part| part.starts_with("sas_")) {
        Some("SAS")
    } else {
        Some("SCSI")
    }
}

fn pcie_link(pci: &Path) -> Option<String> {
    let link = |speed: &str, width: &str| {
        let speed = text(pci, speed)?;
        let rate = speed.split(' ').next()?;
        let (_, generation) = PCIE_GENERATIONS.iter().find(|(known, _)| *known == rate)?;
        Some(format!("PCIe {generation} x{}", text(pci, width)?))
    };
    let current = link("current_link_speed", "current_link_width")?;
    Some(match link("max_link_speed", "max_link_width") {
        Some(max) if max != current => format!("{current}, the drive can do {max}"),
        _ => current,
    })
}

fn chosen(line: &str) -> Option<String> {
    let (_, rest) = line.split_once('[')?;
    Some(rest.split_once(']')?.0.to_string())
}

fn read_temperature(device: &Path) -> Option<i64> {
    let sensors = |dir: PathBuf| {
        let names = entries(&dir).into_iter();
        names
            .filter(|name| name.starts_with("hwmon") && name != "hwmon")
            .map(move |name| dir.join(name))
    };
    let mut dirs = sensors(device.to_path_buf()).chain(sensors(device.join("hwmon")));
    let millidegrees = dirs.find_map(|dir| text(&dir, "temp1_input"))?;
    Some(millidegrees.parse::<i64>().ok()? / 1000)
}

fn read_activity(dir: &Path) -> Option<Activity> {
    let line = text(dir, "stat")?;
    let numbers: Vec<u64> = line
        .split_whitespace()
        .filter_map(|word| word.parse().ok())
        .collect();
    Some(Activity {
        read: numbers.get(2)? * SECTOR,
        written: numbers.get(6)? * SECTOR,
        busy_millis: *numbers.get(9)?,
    })
}
