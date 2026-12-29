//! Keeping only stale projects (ADR-0005, `--older-than`).

use std::time::{Duration, SystemTime};

use crate::model::Artifact;

/// True when `last_modified` is at least `min_age` before `now`.
/// Unknown times and times in the future are never old enough.
#[must_use]
pub fn is_older_than(
    last_modified: Option<SystemTime>,
    now: SystemTime,
    min_age: Duration,
) -> bool {
    match last_modified.map(|time| now.duration_since(time)) {
        Some(Ok(age)) => age >= min_age,
        _ => false,
    }
}

/// Drops artifacts whose project is younger than `min_age`.
pub fn retain_older_than(artifacts: &mut Vec<Artifact>, now: SystemTime, min_age: Duration) {
    artifacts.retain(|artifact| is_older_than(artifact.last_modified, now, min_age));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const DAY: Duration = Duration::from_hours(24);

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_hours(500_000)
    }

    #[test]
    fn boundary_is_old_enough() {
        assert!(is_older_than(Some(now() - 30 * DAY), now(), 30 * DAY));
    }

    #[test]
    fn one_second_less_is_not() {
        let time = now() - 30 * DAY + Duration::from_secs(1);
        assert!(!is_older_than(Some(time), now(), 30 * DAY));
    }

    #[test]
    fn unknown_time_is_not() {
        assert!(!is_older_than(None, now(), Duration::ZERO));
    }

    #[test]
    fn future_time_is_not() {
        assert!(!is_older_than(Some(now() + DAY), now(), 30 * DAY));
    }

    #[test]
    fn zero_age_keeps_every_known_time() {
        let artifact = |last_modified| Artifact {
            path: PathBuf::from("/p/target"),
            dir_name: "target".into(),
            rule: "rust".into(),
            project: PathBuf::from("/p"),
            last_modified,
            size_bytes: 0,
        };
        let mut artifacts = vec![
            artifact(Some(now())),
            artifact(Some(now() - 400 * DAY)),
            artifact(None),
        ];
        retain_older_than(&mut artifacts, now(), Duration::ZERO);
        assert_eq!(artifacts.len(), 2);
        assert!(artifacts.iter().all(|a| a.last_modified.is_some()));
    }
}
