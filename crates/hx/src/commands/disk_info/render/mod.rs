//! What `hx disk-info` prints: a headline, then one section after another.

mod compare;
mod drive;
mod layers;
mod results;
mod sheet;

use hx_core::human::format_size;
use hx_disk_info::{
    DiskInfo, Drive, Finding, Inspection, Layer, LayerKind, Medium, Verdict, verdict::percent,
    verdict::verdict,
};
use ratatui::crossterm::terminal;

use crate::ui::paint::{Paint, Tone};
pub use drive::{format_capacity, medium_name};
use sheet::{Mark, Sheet, shorten};

const DEFAULT_WIDTH: usize = 80;
const MAX_WIDTH: usize = 100;

/// The verdicts, from the worst to the best, as they are printed.
#[cfg(test)]
pub const VERDICT_WORDS: &[&str] = &["FAILING", "NEEDS ATTENTION", "HEALTHY", "HEALTH UNKNOWN"];

/// The width of the terminal within reason, or the usual one.
pub fn page_width() -> usize {
    let columns = terminal::size().map_or(DEFAULT_WIDTH, |(columns, _)| columns.into());
    columns.clamp(DEFAULT_WIDTH, MAX_WIDTH)
}

/// Everything about a disk, line by line.
pub fn page(
    info: &DiskInfo,
    inspection: &Inspection,
    findings: &[Finding],
    paint: Paint,
    width: usize,
) -> Vec<String> {
    let mut sheet = Sheet::new(paint, width);
    add_headline(&mut sheet, info, inspection, findings);
    sheet.heading("Layers");
    layers::add_tree(&mut sheet, info);
    compare::add_drives(&mut sheet, info, findings);
    add_space(&mut sheet, info, inspection);
    if let Some(layer) = info.selected_layer() {
        layers::add_details(&mut sheet, layer, inspection);
    }
    for drive in &info.drives {
        drive::add_drive(&mut sheet, drive);
        drive::add_health(&mut sheet, drive);
    }
    if let Some(tests) = &inspection.tests {
        results::add_results(&mut sheet, tests);
    }
    sheet.into_lines()
}

fn add_headline(sheet: &mut Sheet, info: &DiskInfo, inspection: &Inspection, findings: &[Finding]) {
    let (mark, words) = match verdict(info, findings) {
        Verdict::Failing => (Mark::Bad, "FAILING"),
        Verdict::Attention => (Mark::Attention, "NEEDS ATTENTION"),
        Verdict::Good => (Mark::Good, "HEALTHY"),
        Verdict::Unknown => (Mark::Unknown, "HEALTH UNKNOWN"),
    };
    let name = info.selected_layer().map_or("", |layer| &layer.name);
    sheet.headline(name, mark, words);
    if let Some(layer) = info.selected_layer() {
        sheet.line(&sheet.paint(Tone::Dim, &summary(layer)));
    }
    if !info.drives.is_empty() && info.drives.iter().all(|drive| drive.is_virtual) {
        let text = "A virtual drive has no health of its own: look at the host.";
        sheet.line(&sheet.paint(Tone::Dim, text));
    }
    if let Some(text) = info.drives.iter().find_map(|it| hint(it, inspection)) {
        sheet.line(&sheet.paint(Tone::Dim, text));
    }
    if !findings.is_empty() {
        sheet.blank();
    }
    for finding in findings {
        let mark = match finding.verdict {
            Verdict::Good => Mark::Hint,
            verdict => Mark::of(verdict),
        };
        let subject = sheet.paint(Tone::Strong, &finding.subject);
        sheet.line(&format!("{} {subject}: {}", sheet.mark(mark), finding.text));
    }
}

fn hint(drive: &Drive, inspection: &Inspection) -> Option<&'static str> {
    if drive.smart.is_some() {
        return None;
    }
    let advice = match drive.medium? {
        Medium::SdCard => {
            "An SD card has no health data: --allow-full-test reads all of it instead."
        }
        Medium::Flash => "A USB stick rarely has health data: --allow-full-test reads all of it.",
        Medium::Hdd | Medium::Ssd => return None,
    };
    let tests = inspection.tests.as_ref();
    match tests.and_then(|tests| tests.surface.as_ref()) {
        None => Some(advice),
        Some(Ok(surface)) if surface.bad_blocks.is_empty() => {
            Some("All of it can be read, but without health data its wear stays unknown.")
        }
        Some(_) => None,
    }
}

fn summary(layer: &Layer) -> String {
    let mut parts = vec![kind_name(layer.kind).to_string()];
    parts.extend(layer.size.map(format_size));
    parts.extend(layer.filesystem.as_ref().map(|fs| fs.kind.clone()));
    if let Some(mount) = layer.mounts.first() {
        parts.push(format!(
            "mounted at {}",
            shorten(&mount.path.display().to_string())
        ));
    }
    parts.join(" · ")
}

fn kind_name(kind: LayerKind) -> &'static str {
    match kind {
        LayerKind::Drive => "drive",
        LayerKind::Partition => "partition",
        LayerKind::Crypt => "encrypted",
        LayerKind::Lvm => "logical volume",
        LayerKind::Raid => "RAID array",
        LayerKind::Mapped => "mapped device",
        LayerKind::Loop => "file as a drive",
        LayerKind::Container => "APFS container",
        LayerKind::Volume => "APFS volume",
    }
}

fn add_space(sheet: &mut Sheet, info: &DiskInfo, inspection: &Inspection) {
    let mounted = info.layers.iter().filter_map(|layer| {
        let mount = layer.mounts.iter().find(|mount| mount.space.is_some())?;
        Some((
            shorten(&mount.path.display().to_string()),
            mount.space?,
            layer.read_only,
        ))
    });
    let mounted: Vec<_> = mounted.collect();
    let mut groups: Vec<_> = inspection.volumes.iter().flatten().collect();
    groups.sort_by_key(|volume| &volume.group);
    groups.dedup_by_key(|volume| &volume.group);
    if mounted.is_empty() && groups.is_empty() {
        return;
    }
    sheet.heading("Space");
    sheet.widen(mounted.iter().map(|(path, ..)| path));
    for (path, space, read_only) in mounted {
        let used = percent(space.used, space.used.saturating_add(space.available));
        let text = format!(
            "{} free of {}",
            format_size(space.available),
            format_size(space.total)
        );
        let tone = if read_only {
            Tone::Accent
        } else {
            fill_tone(used)
        };
        sheet.meter(&path, used, tone, &format!("{used:>3}%  {text}"));
    }
    for group in groups {
        let used = percent(
            group.group_size.saturating_sub(group.group_free),
            group.group_size,
        );
        let text = format!(
            "{} of {} not given to a volume",
            format_size(group.group_free),
            format_size(group.group_size)
        );
        let name = format!("group {}", group.group);
        sheet.meter(&name, used, Tone::Accent, &format!("{used:>3}%  {text}"));
    }
}

fn fill_tone(percent: u64) -> Tone {
    match percent {
        95.. => Tone::Bad,
        90..95 => Tone::Attention,
        _ => Tone::Good,
    }
}

#[cfg(test)]
mod tests;
