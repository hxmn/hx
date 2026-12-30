use std::fs;
use std::path::{Path, PathBuf};

use crate::model::Mount;
use crate::read::read_space;

struct MountEntry {
    number: String,
    source: PathBuf,
    path: PathBuf,
    options: String,
}

/// Everything that is mounted.
pub struct MountTable(Vec<MountEntry>);

impl MountTable {
    pub fn read(mountinfo: &Path) -> Self {
        let text = fs::read(mountinfo).unwrap_or_default();
        Self::parse(&String::from_utf8_lossy(&text))
    }

    fn parse(text: &str) -> Self {
        Self(text.lines().filter_map(parse_line).collect())
    }

    pub fn of_device(&self, number: &str, id: &str, path: &Path) -> Vec<Mount> {
        let kernel_path = Path::new("/dev").join(id);
        let entries = self.0.iter().filter(|entry| {
            // btrfs has a number of its own: docs/specs/SPEC-0008-disks.md
            entry.number == number || entry.source == path || entry.source == kernel_path
        });
        entries
            .map(|entry| Mount {
                path: entry.path.clone(),
                options: entry.options.clone(),
                space: read_space(&entry.path),
            })
            .collect()
    }
}

fn parse_line(line: &str) -> Option<MountEntry> {
    let (place, filesystem) = line.split_once(" - ")?;
    let mut place = place.split(' ').skip(2);
    Some(MountEntry {
        number: place.next()?.to_string(),
        path: unescape(place.nth(1)?).into(),
        options: place.next()?.to_string(),
        source: unescape(filesystem.split(' ').nth(1)?).into(),
    })
}

fn unescape(text: &str) -> String {
    [
        ("\\040", " "),
        ("\\011", "\t"),
        ("\\012", "\n"),
        ("\\134", "\\"),
    ]
    .iter()
    .fold(text.to_string(), |text, (from, to)| text.replace(from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOUNTINFO: &str = "\
49 1 253:1 / / rw,relatime shared:1 - ext4 /dev/vda1 rw,discard
50 49 0:38 /@ /mnt/my\\040disk rw,noatime shared:9 master:1 - btrfs /dev/mapper/data rw
51 49 0:5 / /proc rw - proc proc rw
";

    #[test]
    fn mounts_are_found_by_number_and_by_source() {
        let table = MountTable::parse(MOUNTINFO);
        let root = table.of_device("253:1", "vda1", Path::new("/dev/vda1"));
        assert_eq!(root.len(), 1);
        assert_eq!(root[0].options, "rw,relatime");
        let data = table.of_device("252:0", "dm-0", Path::new("/dev/mapper/data"));
        assert_eq!(data[0].path, Path::new("/mnt/my disk"));
        assert_eq!(data[0].space, None);
        let none = table.of_device("8:0", "sda", Path::new("/dev/sda"));
        assert_eq!(none, []);
    }
}
