//! What macOS says about a disk: docs/specs/SPEC-0008-disks.md

mod health;
mod profile;

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use plist::{Dictionary, Value};

use crate::graph::{Parents, natural_key, needed_drives, related};
use crate::model::{DiskInfo, Drive, Filesystem, Layer, LayerKind, Medium, Mount, Partition};
use crate::read::{ReadError, read_space};

// The slot of a Mac, not a card reader on USB: docs/specs/SPEC-0008-disks.md
const SD_BUS: &str = "Secure Digital";

/// Runs a program and returns what it printed.
pub type Run<'a> = dyn Fn(&str, &[&str]) -> io::Result<Vec<u8>> + 'a;

/// `disk3s1` for `/dev/disk3s1` and for `/dev/rdisk3s1`.
pub fn disk_id(path: &Path) -> Option<String> {
    let name = path.strip_prefix("/dev").ok()?.to_str()?;
    let name = name.strip_prefix('r').unwrap_or(name);
    let number = name.strip_prefix("disk")?;
    number
        .starts_with(|c: char| c.is_ascii_digit())
        .then(|| name.to_string())
}

pub fn run(program: &str, args: &[&str]) -> io::Result<Vec<u8>> {
    let output = Command::new(Path::new("/usr/sbin").join(program))
        .args(args)
        .output()?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(io::Error::other(format!("{program}: {}", output.status)))
    }
}

pub fn read_disk(selected: &str, run: &Run) -> Result<DiskInfo, ReadError> {
    let list = run_diskutil(&["list", "-plist"], run)?;
    let mut parents = read_parents(&list);
    let mut selected_info = None;
    if !parents.contains_key(selected) {
        let info = read_info(selected, run)?;
        let below = string(&info, "ParentWholeDisk").filter(|id| id != selected);
        parents.insert(selected.to_string(), below.into_iter().collect());
        selected_info = Some(info);
    }
    let ids = related(&parents, selected);
    let mut info = DiskInfo {
        selected: selected.to_string(),
        ..DiskInfo::default()
    };
    for id in &ids {
        let known = selected_info.take_if(|_| id == selected);
        let details = match known {
            Some(details) => details,
            None if id == selected => read_info(id, run)?,
            None => read_info(id, run).unwrap_or_default(),
        };
        let below = parents.get(id).cloned().unwrap_or_default();
        if below.is_empty() {
            info.drives.push(read_drive(id, &details));
        }
        let listed: Vec<String> = below.into_iter().filter(|id| ids.contains(id)).collect();
        let mut layer = read_layer(id, listed, &details, &list);
        // Fusion drives and joined disks keep one copy: docs/specs/SPEC-0008-disks.md
        layer.needed_drives = needed_drives(&parents, id, &|_| Some(0));
        info.layers.push(layer);
    }
    profile::complete_drives(&mut info.drives, run);
    Ok(info)
}

pub fn list_drives(run: &Run) -> Result<Vec<Drive>, ReadError> {
    let parents = read_parents(&run_diskutil(&["list", "-plist"], run)?);
    let mut drives = Vec::new();
    for (id, _) in parents.iter().filter(|(_, below)| below.is_empty()) {
        let drive = read_drive(id, &read_info(id, run)?);
        if !drive.is_virtual {
            drives.push(drive);
        }
    }
    drives.sort_by_key(|drive| natural_key(&drive.id));
    profile::complete_drives(&mut drives, run);
    Ok(drives)
}

fn run_diskutil(args: &[&str], run: &Run) -> Result<Dictionary, ReadError> {
    let output = run("diskutil", args).map_err(ReadError::Diskutil)?;
    let value = Value::from_reader(io::Cursor::new(output)).map_err(ReadError::Plist)?;
    Ok(value.into_dictionary().unwrap_or_default())
}

fn read_info(id: &str, run: &Run) -> Result<Dictionary, ReadError> {
    run_diskutil(&["info", "-plist", id], run)
}

fn read_parents(list: &Dictionary) -> Parents {
    let mut parents = Parents::new();
    for disk in dictionaries(list, "AllDisksAndPartitions") {
        let Some(id) = string(disk, "DeviceIdentifier") else {
            continue;
        };
        let stores = dictionaries(disk, "APFSPhysicalStores")
            .filter_map(|store| string(store, "DeviceIdentifier"));
        parents.insert(id.clone(), stores.collect());
        let partitions = dictionaries(disk, "Partitions");
        for part in partitions.chain(dictionaries(disk, "APFSVolumes")) {
            let Some(part_id) = string(part, "DeviceIdentifier") else {
                continue;
            };
            for snapshot in dictionaries(part, "MountedSnapshots") {
                if let Some(path) = string(snapshot, "SnapshotBSD") {
                    let snapshot_id = path.trim_start_matches("/dev/").to_string();
                    parents.insert(snapshot_id, vec![part_id.clone()]);
                }
            }
            parents.insert(part_id, vec![id.clone()]);
        }
    }
    parents
}

fn read_layer(id: &str, parents: Vec<String>, info: &Dictionary, list: &Dictionary) -> Layer {
    let is_whole = boolean(info, "WholeDisk") == Some(true);
    let kind = match (is_whole, parents.is_empty()) {
        (_, true) => LayerKind::Drive,
        (true, false) => LayerKind::Container,
        (false, false) if is_volume(id, list) => LayerKind::Volume,
        (false, false) => LayerKind::Partition,
    };
    let label = string(info, "VolumeName");
    let filesystem = string(info, "FilesystemType").map(|kind| Filesystem {
        kind,
        label: label.clone(),
        uuid: string(info, "VolumeUUID"),
        ..Filesystem::default()
    });
    let mount_point = string(info, "MountPoint");
    // Nothing that is not mounted has a writable volume: docs/specs/SPEC-0008-disks.md
    let is_read_only = boolean(info, "WritableMedia") == Some(false)
        || mount_point.is_some() && boolean(info, "WritableVolume") == Some(false);
    let mount = mount_point.map(|path| Mount {
        space: read_space(Path::new(&path)),
        path: path.into(),
        options: if is_read_only { "ro" } else { "rw" }.to_string(),
    });
    let is_encrypted = ["FileVault", "Encryption"]
        .iter()
        .any(|key| boolean(info, key) == Some(true));
    Layer {
        id: id.to_string(),
        name: id.to_string(),
        path: device_path(id),
        kind,
        size: unsigned(info, "Size").or_else(|| unsigned(info, "TotalSize")),
        parents,
        needed_drives: Vec::new(),
        read_only: is_read_only,
        filesystem,
        mounts: mount.into_iter().collect(),
        partition: (kind == LayerKind::Partition).then(|| Partition {
            number: id.rsplit('s').next().and_then(|digits| digits.parse().ok()),
            purpose: string(info, "Content"),
            label,
            uuid: string(info, "DiskUUID"),
        }),
        detail: is_encrypted.then(|| "encrypted".to_string()),
        degraded: false,
    }
}

fn is_volume(id: &str, list: &Dictionary) -> bool {
    let mut disks = dictionaries(list, "AllDisksAndPartitions");
    let is_partition = disks.any(|disk| {
        dictionaries(disk, "Partitions")
            .any(|part| string(part, "DeviceIdentifier").as_deref() == Some(id))
    });
    !is_partition
}

fn read_drive(id: &str, info: &Dictionary) -> Drive {
    let bus = string(info, "BusProtocol");
    let is_virtual = string(info, "VirtualOrPhysical").as_deref() == Some("Virtual")
        || bus.as_deref() == Some("Disk Image");
    let is_removable = boolean(info, "RemovableMedia") == Some(true);
    let medium = match boolean(info, "SolidState") {
        _ if bus.as_deref() == Some(SD_BUS) => Some(Medium::SdCard),
        _ if bus.as_deref() == Some("USB") && is_removable => Some(Medium::Flash),
        Some(true) => Some(Medium::Ssd),
        Some(false) => Some(Medium::Hdd),
        None => None,
    };
    let table = string(info, "Content").map(|content| match content.as_str() {
        "GUID_partition_scheme" => "gpt".to_string(),
        "FDisk_partition_scheme" => "mbr".to_string(),
        _ => content,
    });
    Drive {
        id: id.to_string(),
        path: device_path(id),
        size: unsigned(info, "Size").or_else(|| unsigned(info, "TotalSize")),
        medium: medium.filter(|_| !is_virtual),
        is_virtual,
        model: string(info, "MediaName").or_else(|| string(info, "IORegistryEntryName")),
        bus,
        logical_sector: unsigned(info, "DeviceBlockSize"),
        partition_table: table,
        removable: is_removable,
        smart: health::from_info(info),
        ..Drive::default()
    }
}

fn device_path(id: &str) -> PathBuf {
    Path::new("/dev").join(id)
}

fn dictionaries<'a>(
    dictionary: &'a Dictionary,
    key: &str,
) -> impl Iterator<Item = &'a Dictionary> + use<'a> {
    let values = dictionary.get(key).and_then(Value::as_array);
    values
        .into_iter()
        .flatten()
        .filter_map(Value::as_dictionary)
}

fn string(dictionary: &Dictionary, key: &str) -> Option<String> {
    let text = dictionary.get(key)?.as_string()?.trim();
    (!text.is_empty()).then(|| text.to_string())
}

fn unsigned(dictionary: &Dictionary, key: &str) -> Option<u64> {
    dictionary.get(key)?.as_unsigned_integer()
}

fn boolean(dictionary: &Dictionary, key: &str) -> Option<bool> {
    dictionary.get(key)?.as_boolean()
}

#[cfg(test)]
mod tests;
