//! What happened to the listed duplicates.

use hx_dedup::Match;

/// What happened to one listed duplicate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Dry run, or not selected.
    Planned,
    Done,
    Failed(String),
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub found: usize,
    pub found_bytes: u64,
    pub done: usize,
    pub done_bytes: u64,
    pub failed: usize,
}

impl Summary {
    /// `outcomes[i]` belongs to `matches[i]`.
    pub fn new(matches: &[Match], outcomes: &[Outcome]) -> Self {
        let mut summary = Summary::default();
        for (m, outcome) in matches.iter().zip(outcomes) {
            summary.found += 1;
            summary.found_bytes += m.size_bytes;
            match outcome {
                Outcome::Planned => {}
                Outcome::Done => {
                    summary.done += 1;
                    summary.done_bytes += m.size_bytes;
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
    use std::path::PathBuf;

    #[test]
    fn summary_counts_outcomes() {
        let found = |size| Match {
            duplicate: PathBuf::from("/d/x"),
            original: PathBuf::from("/o/x"),
            size_bytes: size,
        };
        let matches = [found(300), found(200), found(100)];
        let outcomes = [
            Outcome::Done,
            Outcome::Failed("Permission denied".into()),
            Outcome::Planned,
        ];
        assert_eq!(
            Summary::new(&matches, &outcomes),
            Summary {
                found: 3,
                found_bytes: 600,
                done: 1,
                done_bytes: 300,
                failed: 1,
            }
        );
        assert_eq!(Summary::new(&[], &[]), Summary::default());
    }
}
