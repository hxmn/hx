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
