//! The JSON report of `hx disk-info`.

mod drive;
mod results;

use std::path::Path;

use hx_disk_info::verdict::verdict;
use hx_disk_info::volume::{Encryption, LogicalVolume};
use hx_disk_info::{DiskInfo, Finding, Inspection, Layer, LayerKind, Mount, Verdict};
use serde::Serialize;

use drive::DriveEntry;
use results::TestsEntry;

/// Every value of `verdict`, `kind`, `medium`, `role`, `level` and `result`.
#[cfg(test)]
pub const DOCUMENTED_NAMES: &[&str] = &[
    "failing",
    "attention",
    "good",
    "unknown",
    "drive",
    "partition",
    "crypt",
    "lvm",
    "raid",
    "mapped",
    "loop",
    "apfs_container",
    "apfs_volume",
    "hdd",
    "ssd",
    "flash",
    "sd_card",
    "array",
    "physical",
    "lite",
    "full",
    "passed",
    "failed",
    "not_run",
];

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema_version: u32,
    pub selected: String,
    pub verdict: &'static str,
    pub findings: Vec<FindingEntry>,
    pub layers: Vec<LayerEntry>,
    pub drives: Vec<DriveEntry>,
    pub volumes: Vec<VolumeEntry>,
    pub encryption: Vec<EncryptionEntry>,
    pub tests: Option<TestsEntry>,
    pub notes: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct FindingEntry {
    pub verdict: &'static str,
    pub subject: String,
    pub text: String,
}

#[derive(Debug, Serialize)]
pub struct LayerEntry {
    pub id: String,
    pub name: String,
    pub path: String,
    pub kind: &'static str,
    pub size: Option<u64>,
    pub parents: Vec<String>,
    pub needed_drives: Vec<String>,
    pub read_only: bool,
    pub degraded: bool,
    pub detail: Option<String>,
    pub partition: Option<PartitionEntry>,
    pub filesystem: Option<FilesystemEntry>,
    pub mounts: Vec<MountEntry>,
}

#[derive(Debug, Serialize)]
pub struct PartitionEntry {
    pub number: Option<u32>,
    pub purpose: Option<String>,
    pub label: Option<String>,
    pub uuid: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct FilesystemEntry {
    #[serde(rename = "type")]
    pub kind: String,
    pub label: Option<String>,
    pub uuid: Option<String>,
    pub errors: Option<u64>,
    pub bytes_written: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct MountEntry {
    pub path: String,
    pub options: String,
    pub total: Option<u64>,
    pub used: Option<u64>,
    pub available: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct VolumeEntry {
    pub name: String,
    pub group: String,
    pub layout: String,
    pub data_percent: Option<f64>,
    pub group_size: u64,
    pub group_free: u64,
    pub group_devices: u64,
}

#[derive(Debug, Serialize)]
pub struct EncryptionEntry {
    pub name: String,
    pub cipher: String,
    pub key_bits: Option<u64>,
}

impl Report {
    pub fn new(
        info: &DiskInfo,
        inspection: &Inspection,
        findings: &[Finding],
        notes: Vec<String>,
    ) -> Self {
        let volumes = inspection.volumes.iter().flatten();
        let encrypted = inspection.encrypted.iter().flatten();
        Self {
            schema_version: 1,
            selected: info.selected.clone(),
            verdict: verdict_name(verdict(info, findings)),
            findings: findings.iter().map(finding_entry).collect(),
            layers: info.layers.iter().map(layer_entry).collect(),
            drives: info
                .drives
                .iter()
                .map(|drive| DriveEntry::new(drive, inspection))
                .collect(),
            volumes: volumes.map(volume_entry).collect(),
            encryption: encrypted.map(encryption_entry).collect(),
            tests: inspection.tests.as_ref().map(TestsEntry::new),
            notes,
        }
    }
}

fn finding_entry(finding: &Finding) -> FindingEntry {
    FindingEntry {
        verdict: verdict_name(finding.verdict),
        subject: finding.subject.clone(),
        text: finding.text.clone(),
    }
}

fn layer_entry(layer: &Layer) -> LayerEntry {
    LayerEntry {
        id: layer.id.clone(),
        name: layer.name.clone(),
        path: path_text(&layer.path),
        kind: kind_name(layer.kind),
        size: layer.size,
        parents: layer.parents.clone(),
        needed_drives: layer.needed_drives.clone(),
        read_only: layer.read_only,
        degraded: layer.degraded,
        detail: layer.detail.clone(),
        partition: layer.partition.as_ref().map(|partition| PartitionEntry {
            number: partition.number,
            purpose: partition.purpose.clone(),
            label: partition.label.clone(),
            uuid: partition.uuid.clone(),
        }),
        filesystem: layer.filesystem.as_ref().map(|filesystem| FilesystemEntry {
            kind: filesystem.kind.clone(),
            label: filesystem.label.clone(),
            uuid: filesystem.uuid.clone(),
            errors: filesystem.errors,
            bytes_written: filesystem.written,
        }),
        mounts: layer.mounts.iter().map(mount_entry).collect(),
    }
}

fn mount_entry(mount: &Mount) -> MountEntry {
    MountEntry {
        path: path_text(&mount.path),
        options: mount.options.clone(),
        total: mount.space.map(|space| space.total),
        used: mount.space.map(|space| space.used),
        available: mount.space.map(|space| space.available),
    }
}

fn volume_entry(volume: &LogicalVolume) -> VolumeEntry {
    let percent = volume.data_percent.as_ref();
    VolumeEntry {
        name: volume.name.clone(),
        group: volume.group.clone(),
        layout: volume.layout.clone(),
        data_percent: percent.and_then(|percent| percent.parse().ok()),
        group_size: volume.group_size,
        group_free: volume.group_free,
        group_devices: volume.group_devices,
    }
}

fn encryption_entry(encryption: &Encryption) -> EncryptionEntry {
    EncryptionEntry {
        name: encryption.name.clone(),
        cipher: encryption.cipher.clone(),
        key_bits: encryption.key_bits,
    }
}

fn verdict_name(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Failing => "failing",
        Verdict::Attention => "attention",
        Verdict::Good => "good",
        Verdict::Unknown => "unknown",
    }
}

fn kind_name(kind: LayerKind) -> &'static str {
    match kind {
        LayerKind::Drive => "drive",
        LayerKind::Partition => "partition",
        LayerKind::Crypt => "crypt",
        LayerKind::Lvm => "lvm",
        LayerKind::Raid => "raid",
        LayerKind::Mapped => "mapped",
        LayerKind::Loop => "loop",
        LayerKind::Container => "apfs_container",
        LayerKind::Volume => "apfs_volume",
    }
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests;
