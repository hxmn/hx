use std::collections::{BTreeMap, BTreeSet};

/// The devices of a system and the devices directly below each.
pub type Parents = BTreeMap<String, Vec<String>>;

/// `selected`, everything below it and everything on top of it. A device
/// comes after those below it.
pub fn related(parents: &Parents, selected: &str) -> Vec<String> {
    let mut found = BTreeSet::new();
    collect(selected, &mut found, &|id| {
        parents.get(id).cloned().unwrap_or_default()
    });
    let mut above = BTreeSet::new();
    collect(selected, &mut above, &|id| {
        let on_top = parents.iter().filter(|(_, below)| {
            let mut ids = below.iter();
            ids.any(|below| below == id)
        });
        on_top.map(|(id, _)| id.clone()).collect()
    });
    found.append(&mut above);

    let mut sorted: Vec<String> = Vec::new();
    while sorted.len() < found.len() {
        let is_ready = |id: &&String| {
            !sorted.contains(id)
                && parents
                    .get(*id)
                    .into_iter()
                    .flatten()
                    .all(|below| !found.contains(below) || sorted.contains(below))
        };
        let mut ready: Vec<String> = found.iter().filter(is_ready).cloned().collect();
        if ready.is_empty() {
            break;
        }
        ready.sort_by_key(|id| natural_key(id));
        sorted.append(&mut ready);
    }
    sorted
}

/// How many of the devices directly below one may fail before its data is
/// lost; `None` when that is not known.
pub type Spare<'a> = dyn Fn(&str) -> Option<usize> + 'a;

/// The drives below `id` whose failure alone loses its data. Where it is not
/// known, a device counts as safe.
pub fn needed_drives(parents: &Parents, id: &str, spare: &Spare) -> Vec<String> {
    let mut below = BTreeSet::new();
    collect(id, &mut below, &|id| {
        parents.get(id).cloned().unwrap_or_default()
    });
    let is_drive = |id: &String| parents.get(id).is_none_or(Vec::is_empty);
    let drives = below.iter().filter(|id| is_drive(id));
    let mut needed: Vec<String> = drives
        .filter(|drive| !survives(parents, id, drive, spare, below.len()))
        .cloned()
        .collect();
    needed.sort_by_key(|id| natural_key(id));
    needed
}

fn survives(parents: &Parents, id: &str, lost: &str, spare: &Spare, depth: usize) -> bool {
    if id == lost {
        return false;
    }
    let below = parents.get(id).map_or(&[][..], Vec::as_slice);
    let Some(depth) = depth.checked_sub(1) else {
        return true;
    };
    let missing = below
        .iter()
        .filter(|below| !survives(parents, below, lost, spare, depth));
    let missing = missing.count();
    missing == 0 || (below.len() > 1 && spare(id).is_none_or(|spare| missing <= spare))
}

fn collect(id: &str, found: &mut BTreeSet<String>, next: &impl Fn(&str) -> Vec<String>) {
    if found.insert(id.to_string()) {
        for id in next(id) {
            collect(&id, found, next);
        }
    }
}

pub fn natural_key(id: &str) -> (String, u64) {
    let stem = id.trim_end_matches(|c: char| c.is_ascii_digit());
    let number = id.get(stem.len()..).and_then(|digits| digits.parse().ok());
    (stem.to_string(), number.unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parents(edges: &[(&str, &[&str])]) -> Parents {
        edges
            .iter()
            .map(|(id, below)| {
                let below = below.iter().map(ToString::to_string).collect();
                (id.to_string(), below)
            })
            .collect()
    }

    #[test]
    fn siblings_of_the_selected_device_are_left_out() {
        let system = parents(&[
            ("sda", &[]),
            ("sda1", &["sda"]),
            ("sda2", &["sda"]),
            ("dm-0", &["sda2"]),
            ("dm-1", &["dm-0"]),
            ("dm-2", &["dm-0"]),
            ("sdb", &[]),
        ]);
        assert_eq!(related(&system, "dm-1"), ["sda", "sda2", "dm-0", "dm-1"]);
        assert_eq!(related(&system, "sda1"), ["sda", "sda1"]);
        assert_eq!(related(&system, "sda").len(), 6);
        assert_eq!(related(&system, "sdb"), ["sdb"]);
    }

    #[test]
    fn an_array_comes_after_all_its_drives() {
        let system = parents(&[("md0", &["sda1", "sdb1"]), ("sda1", &["sda"])]);
        assert_eq!(related(&system, "md0"), ["sda", "sdb1", "sda1", "md0"]);
    }

    #[test]
    fn a_volume_needs_the_drives_that_nothing_replaces() {
        let system = parents(&[
            ("sda1", &["sda"]),
            ("sdb1", &["sdb"]),
            ("mirror", &["sda1", "sdb1"]),
            ("joined", &["sda1", "sdb1"]),
            ("odd", &["sda1", "sdb1"]),
            ("top", &["mirror", "sdc"]),
            ("on odd", &["odd"]),
            ("odd of one", &["sda1"]),
        ]);
        let spare = |id: &str| match id {
            "mirror" => Some(1),
            "odd" | "odd of one" => None,
            _ => Some(0),
        };
        let needed = |id| needed_drives(&system, id, &spare);
        assert_eq!(needed("joined"), ["sda", "sdb"]);
        assert_eq!(needed("mirror"), Vec::<String>::new());
        assert_eq!(needed("odd"), Vec::<String>::new());
        assert_eq!(needed("on odd"), Vec::<String>::new());
        assert_eq!(needed("odd of one"), ["sda"]);
        assert_eq!(needed("top"), ["sdc"]);
        assert_eq!(needed("sda1"), ["sda"]);
        assert_eq!(needed("sda"), ["sda"]);
    }

    #[test]
    fn partitions_are_sorted_by_number() {
        let system = parents(&[("sda10", &["sda"]), ("sda2", &["sda"]), ("sda", &[])]);
        assert_eq!(related(&system, "sda"), ["sda", "sda2", "sda10"]);
    }

    #[test]
    fn a_loop_in_the_graph_ends() {
        let system = parents(&[("a", &["b"]), ("b", &["a"])]);
        assert_eq!(related(&system, "a"), Vec::<String>::new());
    }
}
