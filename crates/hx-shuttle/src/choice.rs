//! Decides which way new connections take: through ssh or through QUIC. The
//! clock is passed in.

use std::collections::VecDeque;
use std::fmt;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    Ssh,
    Quic,
}

impl fmt::Display for Transport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Transport::Ssh => "ssh",
            Transport::Quic => "QUIC",
        })
    }
}

/// Latencies are compared over this time.
const SPAN: Duration = Duration::from_secs(10);

/// QUIC is trusted after so many answers.
const ENOUGH: usize = 3;

/// QUIC may be this much slower and is still used: under load it is better.
const LEAVE: Duration = Duration::from_millis(10);

/// To be used again it must be closer, so that the choice does not flap.
const RETURN: Duration = Duration::from_millis(5);

#[derive(Debug)]
pub struct Choice {
    ssh: Window,
    quic: Window,
    used: Transport,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            ssh: Window::default(),
            quic: Window::default(),
            used: Transport::Ssh,
        }
    }
}

impl Choice {
    /// Adds a measurement. Returns the way to use from now on, if it has
    /// changed.
    pub fn add(&mut self, now: Duration, via: Transport, latency: Duration) -> Option<Transport> {
        match via {
            Transport::Ssh => self.ssh.0.push_back((now, latency)),
            Transport::Quic => self.quic.0.push_back((now, latency)),
        }
        self.ssh.forget(now);
        self.quic.forget(now);
        let quic = self.quic.middle().filter(|_| self.quic.0.len() >= ENOUGH)?;
        // Without an answer from ssh there is nothing better than QUIC.
        let good = self.ssh.middle().is_none_or(|ssh| {
            let more = match self.used {
                Transport::Quic => LEAVE,
                Transport::Ssh => RETURN,
            };
            quic <= ssh + more
        });
        self.switch(if good {
            Transport::Quic
        } else {
            Transport::Ssh
        })
    }

    /// QUIC is dead. What it measured counts no more.
    pub fn quic_died(&mut self) -> Option<Transport> {
        self.quic.0.clear();
        self.switch(Transport::Ssh)
    }

    fn switch(&mut self, to: Transport) -> Option<Transport> {
        (std::mem::replace(&mut self.used, to) != to).then_some(to)
    }
}

/// The latencies of the last seconds.
#[derive(Debug, Default)]
struct Window(VecDeque<(Duration, Duration)>);

impl Window {
    fn forget(&mut self, now: Duration) {
        while self.0.front().is_some_and(|(at, _)| *at + SPAN < now) {
            self.0.pop_front();
        }
    }

    /// The median: a single slow answer decides nothing.
    fn middle(&self) -> Option<Duration> {
        let mut latencies: Vec<Duration> = self.0.iter().map(|(_, latency)| *latency).collect();
        latencies.sort_unstable();
        latencies.get(latencies.len() / 2).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Transport::{Quic, Ssh};

    /// One answer of each per second. Returns the changes and when.
    fn run(answers: impl IntoIterator<Item = (u64, u64)>) -> Vec<(usize, Transport)> {
        let mut choice = Choice::default();
        let mut changes = Vec::new();
        for (second, (ssh, quic)) in answers.into_iter().enumerate() {
            let now = Duration::from_secs(second as u64);
            for (via, millis) in [(Ssh, ssh), (Quic, quic)] {
                let change = choice.add(now, via, Duration::from_millis(millis));
                changes.extend(change.map(|to| (second, to)));
            }
        }
        changes
    }

    #[test]
    fn quic_is_used_after_three_answers() {
        assert_eq!(run([(30, 31); 20]), [(2, Quic)]);
        assert_eq!(run([(30, 31); 2]), []);
        assert_eq!(run([(30, 60); 20]), []);
    }

    #[test]
    fn a_slow_quic_is_left_and_a_single_slow_answer_is_not() {
        let slow = |from: usize, len: usize| {
            let quic = move |second| {
                if (from..from + len).contains(&second) {
                    90
                } else {
                    30
                }
            };
            run((0..40).map(move |second| (30, quic(second))))
        };
        assert_eq!(slow(10, 1), [(2, Quic)]);
        let changes = slow(10, 15);
        assert_eq!(changes.len(), 3, "{changes:?}");
        assert_eq!(changes[1].1, Ssh);
        assert_eq!(changes[2].1, Quic);
    }

    #[test]
    fn it_does_not_flap_near_the_limit() {
        assert_eq!(run([(30, 38); 60]), []);
        let near = [(30, 30); 10].into_iter().chain([(30, 38); 60]);
        assert_eq!(run(near), [(2, Quic)]);
    }

    #[test]
    fn a_dead_quic_must_prove_itself_again() {
        let mut choice = Choice::default();
        let ms = Duration::from_millis(20);
        for second in 0..5 {
            choice.add(Duration::from_secs(second), Quic, ms);
        }
        assert_eq!(choice.quic_died(), Some(Ssh));
        assert_eq!(choice.quic_died(), None);
        let now = Duration::from_secs(6);
        assert_eq!(choice.add(now, Quic, ms), None);
        assert_eq!(choice.add(now, Quic, ms), None);
        assert_eq!(choice.add(now, Quic, ms), Some(Quic));
    }
}
