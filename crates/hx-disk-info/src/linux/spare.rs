use std::path::Path;

use super::{entries, layer_kind, number, text};
use crate::model::LayerKind;

const PARTS_OF_COPIES: [&str; 7] = [
    "_rimage_", "_rmeta_", "_mimage_", "_cdata", "_cmeta", "_cvol", "pvmove",
];

/// How many of the devices directly below may fail before the data of `id` is
/// lost; `None` when Linux does not say: docs/specs/SPEC-0008-disks.md
pub fn read_spare(id: &str, dir: &Path) -> Option<usize> {
    match layer_kind(id, dir) {
        LayerKind::Raid => array_spare(dir),
        LayerKind::Lvm => volume_spare(dir),
        LayerKind::Partition | LayerKind::Crypt | LayerKind::Loop => Some(0),
        _ => None,
    }
}

fn array_spare(dir: &Path) -> Option<usize> {
    let drives = usize::try_from(number(dir, "md/raid_disks")?).ok()?;
    match text(dir, "md/level")?.as_str() {
        "linear" | "raid0" => Some(0),
        "raid1" => Some(drives.saturating_sub(1)),
        "raid4" | "raid5" | "raid10" => Some(1),
        "raid6" => Some(2),
        _ => None,
    }
}

fn volume_spare(dir: &Path) -> Option<usize> {
    let slaves = dir.join("slaves");
    let below = entries(&slaves).into_iter();
    let mut names: Vec<String> = below
        .filter_map(|id| text(&slaves.join(id), "dm/name"))
        .collect();
    names.extend(text(dir, "dm/name").filter(|name| name.contains("pvmove")));
    let has_copies = names
        .iter()
        .any(|name| PARTS_OF_COPIES.iter().any(|part| name.contains(part)));
    (!has_copies).then_some(0)
}
