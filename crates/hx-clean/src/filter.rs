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
mod tests;
