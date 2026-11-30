//! What happened to the listed items.

use hx_mac_clean::Item;

/// What happened to one listed item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    WouldDelete,
    Deleted,
    Failed(String),
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub found: usize,
    pub found_bytes: u64,
    pub deleted: usize,
    pub deleted_bytes: u64,
    pub failed: usize,
    pub fresh_leftovers: usize,
}

impl Summary {
    /// `outcomes[i]` belongs to `items[i]`.
    pub fn new(items: &[Item], outcomes: &[Outcome], fresh_leftovers: usize) -> Self {
        let mut summary = Summary {
            fresh_leftovers,
            ..Default::default()
        };
        for (item, outcome) in items.iter().zip(outcomes) {
            summary.found += 1;
            summary.found_bytes += item.size_bytes;
            match outcome {
                Outcome::WouldDelete => {}
                Outcome::Deleted => {
                    summary.deleted += 1;
                    summary.deleted_bytes += item.size_bytes;
                }
                Outcome::Failed(_) => summary.failed += 1,
            }
        }
        summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hx_mac_clean::Kind;
    use std::path::PathBuf;

    fn item(size: u64) -> Item {
        Item {
            path: PathBuf::from("/Users/u/Library/Caches/x"),
            kind: Kind::Cache,
            bundle_id: None,
            last_modified: None,
            size_bytes: size,
        }
    }

    #[test]
    fn summary_counts_outcomes() {
        let items = [item(300), item(200), item(100)];
        let outcomes = [
            Outcome::Deleted,
            Outcome::Failed("Permission denied".into()),
            Outcome::WouldDelete,
        ];
        assert_eq!(
            Summary::new(&items, &outcomes, 2),
            Summary {
                found: 3,
                found_bytes: 600,
                deleted: 1,
                deleted_bytes: 300,
                failed: 1,
                fresh_leftovers: 2,
            }
        );
        assert_eq!(Summary::new(&[], &[], 0), Summary::default());
    }
}
