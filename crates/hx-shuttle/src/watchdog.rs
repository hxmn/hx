//! Decides when the connection is dead, and what follows. The clock is
//! passed in.

use std::time::Duration;

/// Silence that is shown, but changes nothing yet.
pub const DEGRADED_AFTER: Duration = Duration::from_secs(3);

const MAX_PAUSE: Duration = Duration::from_secs(30);

/// How well the server answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Health {
    /// It answers.
    Good,
    /// It is late.
    Degraded,
    /// It has been silent for too long.
    Dead,
}

/// Judges a connection by the time since its last byte.
#[derive(Debug, Clone)]
pub struct Watchdog {
    dead_after: Duration,
    health: Health,
}

impl Watchdog {
    /// Declares a server dead that is silent for this long.
    #[must_use]
    pub fn new(dead_after: Duration) -> Self {
        Self {
            dead_after,
            health: Health::Good,
        }
    }

    /// The new health, if it has changed.
    pub fn check(&mut self, silence: Duration) -> Option<Health> {
        let health = if silence >= self.dead_after {
            Health::Dead
        } else if silence >= DEGRADED_AFTER {
            Health::Degraded
        } else {
            Health::Good
        };
        (health != self.health).then(|| {
            self.health = health;
            health
        })
    }
}

/// Pauses between attempts to reconnect: 1, 2, 4 ... 30 seconds.
#[derive(Debug, Clone)]
pub struct RetryPauses(Duration);

impl Default for RetryPauses {
    fn default() -> Self {
        Self(Duration::from_secs(1))
    }
}

impl Iterator for RetryPauses {
    type Item = Duration;

    fn next(&mut self) -> Option<Duration> {
        let pause = self.0;
        self.0 = (pause * 2).min(MAX_PAUSE);
        Some(pause)
    }
}

/// What happens when the connection is dead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reaction {
    /// Keep the lock and reconnect. The command, if any, runs meanwhile.
    Reconnect,
    /// Undo the lock, run the command to its end, and exit.
    Restore,
}

impl Reaction {
    /// What to do, given whether `--restore` was passed.
    #[must_use]
    pub fn new(restore: bool) -> Self {
        if restore {
            Reaction::Restore
        } else {
            Reaction::Reconnect
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn silence_degrades_then_kills() {
        let mut watchdog = Watchdog::new(secs(15));
        assert_eq!(watchdog.check(secs(0)), None);
        assert_eq!(watchdog.check(secs(2)), None);
        assert_eq!(watchdog.check(secs(3)), Some(Health::Degraded));
        assert_eq!(watchdog.check(secs(14)), None);
        assert_eq!(watchdog.check(secs(1)), Some(Health::Good));
        assert_eq!(watchdog.check(secs(15)), Some(Health::Dead));
    }

    #[test]
    fn a_short_limit_skips_the_warning() {
        let mut watchdog = Watchdog::new(secs(2));
        assert_eq!(watchdog.check(secs(2)), Some(Health::Dead));
    }

    #[test]
    fn pauses_grow_to_a_limit() {
        let seconds: Vec<u64> = RetryPauses::default()
            .take(7)
            .map(|p| p.as_secs())
            .collect();
        assert_eq!(seconds, [1, 2, 4, 8, 16, 30, 30]);
    }
}
