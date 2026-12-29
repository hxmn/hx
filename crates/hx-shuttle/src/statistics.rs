//! Counters shared by everything that moves packets.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use crate::activity::Activity;

/// What went through the tunnel, and what was refused.
#[derive(Debug, Default)]
pub struct Counters {
    /// Payload bytes from the server to programs.
    pub down: AtomicU64,
    /// Payload bytes from programs to the server.
    pub up: AtomicU64,
    /// TCP connections open now.
    pub connections: AtomicUsize,
    /// DNS lookups.
    pub dns: AtomicU64,
    /// UDP packets that were refused.
    pub rejected_udp: AtomicU64,
    /// Pings that were refused.
    pub rejected_icmp: AtomicU64,
    /// The connections and DNS queries one by one.
    pub activity: Activity,
}

impl Counters {
    /// Adds to one of the counters.
    pub fn add(counter: &AtomicU64, amount: usize) {
        counter.fetch_add(amount as u64, Ordering::Relaxed);
    }
}

/// Round-trip times of the whole run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LatencyTotals {
    count: u32,
    total: Duration,
    range: Option<(Duration, Duration)>,
}

/// Shortest, average and longest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LatencySummary {
    /// The shortest.
    pub min: Duration,
    /// The mean of all.
    pub average: Duration,
    /// The longest.
    pub max: Duration,
}

impl LatencyTotals {
    /// Adds a measurement.
    pub fn add(&mut self, latency: Duration) {
        self.count = self.count.saturating_add(1);
        self.total += latency;
        let (min, max) = self.range.unwrap_or((latency, latency));
        self.range = Some((min.min(latency), max.max(latency)));
    }

    /// `None` before the first answer.
    #[must_use]
    pub fn summary(&self) -> Option<LatencySummary> {
        let (min, max) = self.range?;
        Some(LatencySummary {
            min,
            average: self.total / self.count,
            max,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latency_is_summed_up() {
        let mut latency = LatencyTotals::default();
        assert_eq!(latency.summary(), None);
        for millis in [20, 10, 60] {
            latency.add(Duration::from_millis(millis));
        }
        let expected = LatencySummary {
            min: Duration::from_millis(10),
            average: Duration::from_millis(30),
            max: Duration::from_millis(60),
        };
        assert_eq!(latency.summary(), Some(expected));
    }
}
