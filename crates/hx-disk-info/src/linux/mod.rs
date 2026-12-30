//! What Linux says about a block device: docs/specs/SPEC-0008-disks.md

mod drive;
mod mounts;
mod spare;
mod udev;

use std::fs;
use std::path::{Path, PathBuf};

use crate::graph::{Parents, natural_key, needed_drives, related};
use crate::model::{DiskInfo, Drive, Filesystem, Layer, LayerKind, Partition};
use crate::read::ReadError;
use mounts::MountTable;
use udev::Properties;

const SECTOR: u64 = 512;

/// Where Linux describes its block devices.
pub struct Linux {
    pub sys: PathBuf,
    pub udev: PathBuf,
    pub mountinfo: PathBuf,
}

impl Default for Linux {
    fn default() -> Self {
        Self {
            sys: "/sys".into(),
            udev: "/run/udev/data".into(),
            mountinfo: "/proc/self/mountinfo".into(),
        }
    }
}

impl Linux {
    pub fn read_disk(&self, major: u32, minor: u32) -> Result<DiskInfo, ReadError> {
        let number = format!("{major}:{minor}");
        let unknown = || ReadError::Unknown { id: number.clone() };
        let link = self.sys.join("dev/block").join(&number);
        let dir = fs::canonicalize(link).map_err(|_| unknown())?;
        let selected = file_name(&dir).ok_or_else(unknown)?;

        let parents = self.read_parents();
        let mounts = MountTable::read(&self.mountinfo);
        let ids = related(&parents, &selected);
        let mut info = DiskInfo {
            selected,
            ..DiskInfo::default()
        };
        let spare = |id: &str| spare::read_spare(id, &self.device_dir(id));
        for id in &ids {
            let dir = self.device_dir(id);
            let properties = Properties::read(&self.udev, &text(&dir, "dev").unwrap_or_default());
            let below = parents.get(id).cloned().unwrap_or_default();
            if below.is_empty() {
                info.drives.push(self.read_drive(id, &dir, &properties));
            }
            let listed = below.into_iter().filter(|id| ids.contains(id)).collect();
            let mut layer = self.read_layer(id, listed, &dir, &properties, &mounts);
            layer.needed_drives = needed_drives(&parents, id, &spare);
            info.layers.push(layer);
        }
        Ok(info)
    }

    pub fn list_drives(&self) -> Vec<Drive> {
        let mut drives: Vec<Drive> = self
            .read_parents()
            .into_iter()
            .filter(|(_, below)| below.is_empty())
            .filter_map(|(id, _)| {
                let dir = self.device_dir(&id);
                let is_hidden = number(&dir, "hidden") == Some(1);
                let number = text(&dir, "dev").unwrap_or_default();
                let drive = self.read_drive(&id, &dir, &Properties::read(&self.udev, &number));
                let is_present = drive.size.is_some_and(|size| size > 0);
                (is_present && !is_hidden && drive.bus.is_some()).then_some(drive)
            })
            .collect();
        drives.sort_by_key(|drive| natural_key(&drive.id));
        drives
    }

    fn device_dir(&self, id: &str) -> PathBuf {
        let link = self.sys.join("class/block").join(id);
        fs::canonicalize(&link).unwrap_or(link)
    }

    fn read_parents(&self) -> Parents {
        let ids = entries(&self.sys.join("class/block"));
        ids.into_iter()
            .map(|id| {
                let dir = self.device_dir(&id);
                let below = if dir.join("partition").exists() {
                    dir.parent().and_then(file_name).into_iter().collect()
                } else {
                    entries(&dir.join("slaves"))
                };
                (id, below)
            })
            .collect()
    }

    fn read_layer(
        &self,
        id: &str,
        parents: Vec<String>,
        dir: &Path,
        properties: &Properties,
        mounts: &MountTable,
    ) -> Layer {
        let mapped_name = text(dir, "dm/name");
        let path = match &mapped_name {
            Some(name) => Path::new("/dev/mapper").join(name),
            None => Path::new("/dev").join(id.replace('!', "/")),
        };
        let kind = layer_kind(id, dir);
        Layer {
            id: id.to_string(),
            kind,
            size: number(dir, "size").map(|sectors| sectors * SECTOR),
            parents,
            needed_drives: Vec::new(),
            read_only: number(dir, "ro") == Some(1),
            filesystem: self.read_filesystem(id, properties),
            mounts: mounts.of_device(&text(dir, "dev").unwrap_or_default(), id, &path),
            partition: (kind == LayerKind::Partition).then(|| read_partition(dir, properties)),
            detail: read_detail(kind, dir),
            degraded: number(dir, "md/degraded").is_some_and(|missing| missing > 0),
            name: mapped_name.unwrap_or_else(|| id.to_string()),
            path,
        }
    }

    fn read_filesystem(&self, id: &str, properties: &Properties) -> Option<Filesystem> {
        let kind = properties.text("ID_FS_TYPE")?;
        let state = self.sys.join("fs").join(&kind).join(id);
        Some(Filesystem {
            kind,
            label: properties.text("ID_FS_LABEL"),
            uuid: properties.text("ID_FS_UUID"),
            errors: number(&state, "errors_count"),
            written: number(&state, "lifetime_write_kbytes").map(|kib| kib * 1024),
        })
    }
}

fn layer_kind(id: &str, dir: &Path) -> LayerKind {
    if dir.join("partition").exists() {
        return LayerKind::Partition;
    }
    if let Some(uuid) = text(dir, "dm/uuid") {
        return match uuid.split('-').next() {
            Some("LVM") => LayerKind::Lvm,
            Some("CRYPT") => LayerKind::Crypt,
            Some(prefix) if prefix.starts_with("part") => LayerKind::Partition,
            _ => LayerKind::Mapped,
        };
    }
    if dir.join("dm").exists() {
        LayerKind::Mapped
    } else if dir.join("md").exists() {
        LayerKind::Raid
    } else if id.starts_with("loop") {
        LayerKind::Loop
    } else {
        LayerKind::Drive
    }
}

fn read_detail(kind: LayerKind, dir: &Path) -> Option<String> {
    match kind {
        LayerKind::Loop => text(dir, "loop/backing_file"),
        LayerKind::Crypt => {
            let uuid = text(dir, "dm/uuid")?;
            uuid.split('-').nth(1).map(str::to_string)
        }
        LayerKind::Raid => {
            let level = text(dir, "md/level")?;
            let drives = number(dir, "md/raid_disks")?;
            let action = text(dir, "md/sync_action").filter(|action| action != "idle");
            let action = action.map(|action| format!(", {action} is running"));
            Some(format!(
                "{level} of {drives} drives{}",
                action.unwrap_or_default()
            ))
        }
        _ => None,
    }
}

fn read_partition(dir: &Path, properties: &Properties) -> Partition {
    let number = number(dir, "partition").and_then(|number| number.try_into().ok());
    Partition {
        number,
        purpose: properties.text("ID_PART_ENTRY_TYPE").map(purpose_name),
        label: properties.text("ID_PART_ENTRY_NAME"),
        uuid: properties.text("ID_PART_ENTRY_UUID"),
    }
}

fn purpose_name(type_id: String) -> String {
    let name = match type_id.to_ascii_lowercase().as_str() {
        "c12a7328-f81f-11d2-ba4b-00a0c93ec93b" | "0xef" => "EFI system",
        "21686148-6449-6e6f-744e-656564454649" => "BIOS boot",
        "bc13c2ff-59e6-4262-a352-b275fd6f7172" => "Linux boot",
        "0fc63daf-8483-4772-8e79-3d69d8477de4" | "0x83" => "Linux files",
        "4f68bce3-e8cd-4db1-96e7-fbcaf984b709" | "b921b045-1df0-41c3-af44-4c6f280d3fae" => {
            "Linux root"
        }
        "933ac7e1-2eb4-4f13-b844-0e14e2aef915" => "Linux home",
        "0657fd6d-a4ab-43c4-84e5-0933c84b4f4f" | "0x82" => "Linux swap",
        "e6d6d379-f507-44c2-a23c-238f2a3df928" | "0x8e" => "LVM",
        "ca7d7ccb-63ed-4c53-861c-1742536059cc" => "LUKS",
        "a19d880f-05fc-4d3b-a006-743f0f84911e" | "0xfd" => "Linux RAID",
        "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7" => "Windows files",
        "e3c9e316-0b5c-4db8-817d-f92df00215ae" => "Windows reserved",
        "de94bba4-06d1-4d40-a16a-bfd50179d6ac" => "Windows recovery",
        "7c3457ef-0000-11aa-aa11-00306543ecac" => "APFS",
        "48465300-0000-11aa-aa11-00306543ecac" => "HFS+",
        _ => return type_id,
    };
    name.to_string()
}

fn file_name(path: &Path) -> Option<String> {
    Some(path.file_name()?.to_str()?.to_string())
}

fn entries(dir: &Path) -> Vec<String> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

fn text(dir: &Path, file: &str) -> Option<String> {
    let text = fs::read_to_string(dir.join(file)).ok()?;
    let text = text.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    (!text.is_empty()).then(|| text.to_string())
}

fn number(dir: &Path, file: &str) -> Option<u64> {
    text(dir, file)?.parse().ok()
}

#[cfg(test)]
mod tests;
