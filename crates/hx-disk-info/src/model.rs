//! What `hx disk-info` knows about a device without root.

use std::path::PathBuf;

use crate::smart::Smart;

/// A device with everything below and above it.
#[derive(Debug, Clone, Default)]
pub struct DiskInfo {
    /// The id of the layer the user named.
    pub selected: String,
    /// The selected layer, all layers below it and all layers on top of it.
    /// A layer comes after those below it.
    pub layers: Vec<Layer>,
    /// More about each layer that has nothing below it.
    pub drives: Vec<Drive>,
}

impl DiskInfo {
    /// The layer the user named.
    #[must_use]
    pub fn selected_layer(&self) -> Option<&Layer> {
        self.layers.iter().find(|layer| layer.id == self.selected)
    }
}

/// A block device.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Layer {
    /// The name the system uses, such as `dm-0`.
    pub id: String,
    /// The name people use, such as `my--vg-root`.
    pub name: String,
    /// Where it is in `/dev`.
    pub path: PathBuf,
    /// What it is.
    pub kind: LayerKind,
    /// Its size in bytes.
    pub size: Option<u64>,
    /// The ids of the layers directly below it, as far as they are listed.
    pub parents: Vec<String>,
    /// The ids of the drives whose failure alone loses its data, also of those
    /// that are not listed. Empty for a mirror, and when that is not known.
    pub needed_drives: Vec<String>,
    /// It cannot be written to.
    pub read_only: bool,
    /// What it is formatted with.
    pub filesystem: Option<Filesystem>,
    /// Where it is mounted.
    pub mounts: Vec<Mount>,
    /// Its entry in the partition table.
    pub partition: Option<Partition>,
    /// More about its kind, such as the level of an array.
    pub detail: Option<String>,
    /// It is an array that has lost drives.
    pub degraded: bool,
}

/// What a layer is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LayerKind {
    /// A drive.
    #[default]
    Drive,
    /// An entry of a partition table.
    Partition,
    /// An encrypted device, opened.
    Crypt,
    /// A logical volume of LVM.
    Lvm,
    /// An array of the Linux md driver.
    Raid,
    /// Another device of the Linux device mapper.
    Mapped,
    /// A file used as a device.
    Loop,
    /// An APFS container.
    Container,
    /// An APFS volume or a snapshot of one.
    Volume,
}

/// What a layer is formatted with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filesystem {
    /// Its type, such as `ext4`.
    pub kind: String,
    /// The name the user gave it.
    pub label: Option<String>,
    /// Its id.
    pub uuid: Option<String>,
    /// How many errors it has recorded.
    pub errors: Option<u64>,
    /// Bytes written to it since it was made.
    pub written: Option<u64>,
}

/// A place where a layer is mounted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    /// The directory.
    pub path: PathBuf,
    /// The mount options, such as `rw,relatime`.
    pub options: String,
    /// How full the file system is.
    pub space: Option<Space>,
}

/// How full a file system is, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Space {
    /// Its size.
    pub total: u64,
    /// What files take.
    pub used: u64,
    /// What a user can still write.
    pub available: u64,
}

/// An entry of a partition table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Partition {
    /// Its number.
    pub number: Option<u32>,
    /// What it is for, in words where hx knows the type.
    pub purpose: Option<String>,
    /// Its name.
    pub label: Option<String>,
    /// Its id.
    pub uuid: Option<String>,
}

/// What stores the data in the end.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drive {
    /// The id of its layer.
    pub id: String,
    /// Where it is in `/dev`.
    pub path: PathBuf,
    /// Its size in bytes.
    pub size: Option<u64>,
    /// What it stores data on; `None` when that is not known.
    pub medium: Option<Medium>,
    /// What it is to a RAID controller that hx can look behind.
    pub raid: Option<RaidRole>,
    /// It belongs to a virtual machine or is not hardware at all.
    pub is_virtual: bool,
    /// The model name.
    pub model: Option<String>,
    /// The serial number.
    pub serial: Option<String>,
    /// The firmware version.
    pub firmware: Option<String>,
    /// Its worldwide unique name.
    pub wwn: Option<String>,
    /// How it is attached, such as `NVMe` or `USB`.
    pub bus: Option<String>,
    /// The speed of that connection.
    pub connection: Option<String>,
    /// Rotations per minute.
    pub rotation_rpm: Option<u64>,
    /// The smallest unit the drive can be asked for, in bytes.
    pub logical_sector: Option<u64>,
    /// The unit it writes, in bytes.
    pub physical_sector: Option<u64>,
    /// The partition table, such as `gpt`.
    pub partition_table: Option<String>,
    /// It can be taken out.
    pub removable: bool,
    /// It takes TRIM.
    pub trim: Option<bool>,
    /// How writes are cached, such as `write back`.
    pub write_cache: Option<String>,
    /// The I/O scheduler.
    pub scheduler: Option<String>,
    /// Degrees Celsius.
    pub temperature: Option<i64>,
    /// What it has done since the system started.
    pub activity: Option<Activity>,
    /// What the system knows about its health without `smartctl`.
    pub smart: Option<Smart>,
}

impl Drive {
    /// Adds what `smartctl` says. It knows better than the system whether the
    /// drive rotates, because USB adapters hide that.
    pub fn set_smart(&mut self, smart: Smart) {
        self.medium = match smart.rotation_rpm {
            Some(0) => Some(Medium::Ssd),
            Some(_) => Some(Medium::Hdd),
            None => self.medium,
        };
        self.size = self.size.or(smart.capacity);
        self.smart = Some(smart);
    }

    /// Whether it can have SMART, so that asking `smartctl` makes sense.
    #[must_use]
    pub fn supports_smart(&self) -> bool {
        !self.is_virtual && self.medium != Some(Medium::SdCard)
    }

    /// The RAID controller that shows it to the system as one drive.
    #[must_use]
    pub fn array_controller(&self) -> Option<u32> {
        match self.raid {
            Some(RaidRole::Array(controller)) => Some(controller),
            _ => None,
        }
    }
}

/// What a drive is to a RAID controller with a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RaidRole {
    /// Several drives, or a part of them, that look like one to the system.
    Array(u32),
    /// A drive behind the controller, which the system does not see.
    Physical(u32),
}

/// What a drive stores data on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Medium {
    /// Rotating disks.
    Hdd,
    /// The flash memory of an SSD, or soldered.
    Ssd,
    /// Flash memory on USB that can be taken out: a stick, or a card in a
    /// reader.
    Flash,
    /// An SD card.
    SdCard,
}

/// What a drive has done since the system started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Activity {
    /// Bytes read.
    pub read: u64,
    /// Bytes written.
    pub written: u64,
    /// Milliseconds with at least one request under way.
    pub busy_millis: u64,
}
