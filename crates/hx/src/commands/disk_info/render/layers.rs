use hx_core::human::format_size;
use hx_disk_info::{DiskInfo, Inspection, Layer, LayerKind};

use super::kind_name;
use super::sheet::{Sheet, shorten};
use crate::ui::paint::Tone;

const SELECTED_SIGN: &str = " ◀";

/// The layers as a tree that grows from the drives.
pub fn add_tree(sheet: &mut Sheet, info: &DiskInfo) {
    let mut rows = Vec::new();
    for layer in info.layers.iter().filter(|layer| layer.parents.is_empty()) {
        collect_rows(info, layer, String::new(), "", &mut rows);
    }
    let name_width = |(branch, layer): &(String, &Layer)| {
        let sign = if layer.id == info.selected { 2 } else { 0 };
        branch.chars().count() + layer.name.chars().count() + sign
    };
    let width = rows.iter().map(name_width).max().unwrap_or(0);
    for row in &rows {
        let (branch, layer) = row;
        let is_selected = layer.id == info.selected;
        let name = if is_selected {
            sheet.paint(Tone::Strong, &layer.name) + &sheet.paint(Tone::Accent, SELECTED_SIGN)
        } else {
            layer.name.clone()
        };
        let gap = " ".repeat(width.saturating_sub(name_width(row)));
        let branch = sheet.paint(Tone::Dim, branch);
        let kind = sheet.paint(Tone::Dim, &format!("{:<15}", kind_name(layer.kind)));
        let size = layer.size.map_or_else(String::new, format_size);
        let content = content(info, layer);
        sheet.line(&format!(
            "{branch}{name}{gap}  {kind}  {size:>9}  {content}"
        ));
    }
}

fn collect_rows<'a>(
    info: &'a DiskInfo,
    layer: &'a Layer,
    branch: String,
    indent: &str,
    rows: &mut Vec<(String, &'a Layer)>,
) {
    let is_root = branch.is_empty();
    rows.push((branch, layer));
    let on_top = info
        .layers
        .iter()
        .filter(|other| other.parents.contains(&layer.id));
    let on_top: Vec<&Layer> = on_top.collect();
    for (index, child) in on_top.iter().enumerate() {
        let is_last = index + 1 == on_top.len();
        let (corner, next) = if is_last {
            ("└─ ", "   ")
        } else {
            ("├─ ", "│  ")
        };
        let indent = if is_root { "" } else { indent };
        let branch = format!("{indent}{corner}");
        collect_rows(info, child, branch, &format!("{indent}{next}"), rows);
    }
}

fn content(info: &DiskInfo, layer: &Layer) -> String {
    let mut parts = Vec::new();
    if layer.kind == LayerKind::Drive {
        let mut drives = info.drives.iter();
        let drive = drives.find(|drive| drive.id == layer.id);
        parts.extend(drive.and_then(|drive| drive.model.clone()));
    }
    parts.extend(layer.detail.as_deref().map(shorten));
    if layer.degraded {
        parts.push("degraded".to_string());
    }
    if let Some(filesystem) = &layer.filesystem {
        parts.push(filesystem.kind.clone());
    } else if let Some(purpose) = layer.partition.as_ref().and_then(|it| it.purpose.clone()) {
        parts.push(purpose);
    }
    if let Some(mount) = layer.mounts.first() {
        parts.push(shorten(&mount.path.display().to_string()));
    }
    parts.join("  ")
}

/// Everything about the layer the user named.
pub fn add_details(sheet: &mut Sheet, layer: &Layer, inspection: &Inspection) {
    sheet.heading(&format!("Device {}", layer.name));
    sheet.field("Path", &layer.path.display().to_string());
    if layer.id != layer.name {
        sheet.field("Kernel name", &layer.id);
    }
    sheet.field("Kind", kind_name(layer.kind));
    sheet.known_field("Details", layer.detail.as_ref());
    let bytes = |size| format!("{} ({size} bytes)", format_size(size));
    sheet.known_field("Size", layer.size.map(bytes));
    sheet.field(
        "Access",
        if layer.read_only {
            "read-only"
        } else {
            "read and write"
        },
    );
    if let Some(partition) = &layer.partition {
        sheet.known_field(
            "Partition",
            partition.number.map(|number| number.to_string()),
        );
        sheet.known_field("Made for", partition.purpose.as_ref());
        sheet.known_field("Partition name", partition.label.as_ref());
        sheet.known_field("Partition UUID", partition.uuid.as_ref());
    }
    if let Some(filesystem) = &layer.filesystem {
        sheet.field("File system", &filesystem.kind);
        sheet.known_field("Label", filesystem.label.as_ref());
        sheet.known_field("UUID", filesystem.uuid.as_ref());
        sheet.known_field(
            "Written",
            filesystem
                .written
                .map(|bytes| format!("{} since the file system was made", format_size(bytes))),
        );
        sheet.known_field("Errors", filesystem.errors.map(|count| count.to_string()));
    }
    for mount in &layer.mounts {
        let options = sheet.paint(Tone::Dim, &mount.options);
        let path = mount.path.display();
        sheet.field("Mounted at", &format!("{path}  {options}"));
    }
    for volume in inspection.volumes.iter().flatten() {
        let devices = match volume.group_devices {
            1 => "one device".to_string(),
            count => format!("{count} devices"),
        };
        let used = volume.data_percent.as_ref();
        let used = used.map(|percent| format!(", {percent}% in use"));
        let text = format!(
            "{}{}, in the group {} on {devices}",
            volume.layout,
            used.unwrap_or_default(),
            volume.group
        );
        sheet.field(&format!("LVM {}", volume.name), &text);
    }
    for encryption in inspection.encrypted.iter().flatten() {
        let key = encryption.key_bits.map(|bits| format!(", {bits}-bit key"));
        let text = format!("{}{}", encryption.cipher, key.unwrap_or_default());
        sheet.field("Encryption", &text);
    }
}
