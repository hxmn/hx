//! Which way new connections take: through ssh or through QUIC (ADR-0010).

use std::collections::VecDeque;
use std::fmt;
use std::time::Duration;

/// A way to the server helper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    /// Inside the ssh connection.
    Ssh,
    /// Straight over UDP.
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

const WINDOW_SPAN: Duration = Duration::from_secs(10);

const MIN_ANSWERS: usize = 3;

// Two margins, so that the choice does not flap: docs/adrs/ADR-0010-shuttle-server-helper-and-transport.md
const LEAVE_MARGIN: Duration = Duration::from_millis(10);

const RETURN_MARGIN: Duration = Duration::from_millis(5);

/// Decides which way new connections take.
#[derive(Debug)]
pub struct TransportChoice {
    ssh: LatencyWindow,
    quic: LatencyWindow,
    used: Transport,
}

impl Default for TransportChoice {
    fn default() -> Self {
        Self {
            ssh: LatencyWindow::default(),
            quic: LatencyWindow::default(),
            used: Transport::Ssh,
        }
    }
}

impl TransportChoice {
    /// Adds a measurement. Returns the way to use from now on, if it has
    /// changed.
    pub fn on_latency(
        &mut self,
        now: Duration,
        via: Transport,
        latency: Duration,
    ) -> Option<Transport> {
        match via {
            Transport::Ssh => self.ssh.0.push_back((now, latency)),
            Transport::Quic => self.quic.0.push_back((now, latency)),
        }
        self.ssh.drop_old(now);
        self.quic.drop_old(now);
        let quic = self
            .quic
            .median()
            .filter(|_| self.quic.0.len() >= MIN_ANSWERS)?;
        let good = self.ssh.median().is_none_or(|ssh| {
            let more = match self.used {
                Transport::Quic => LEAVE_MARGIN,
                Transport::Ssh => RETURN_MARGIN,
            };
            quic <= ssh + more
        });
        self.switch_to(if good {
            Transport::Quic
        } else {
            Transport::Ssh
        })
    }

    /// QUIC is dead. What it measured counts no more.
    pub fn on_quic_down(&mut self) -> Option<Transport> {
        self.quic.0.clear();
        self.switch_to(Transport::Ssh)
    }

    fn switch_to(&mut self, to: Transport) -> Option<Transport> {
        (std::mem::replace(&mut self.used, to) != to).then_some(to)
    }
}

#[derive(Debug, Default)]
struct LatencyWindow(VecDeque<(Duration, Duration)>);

impl LatencyWindow {
    fn drop_old(&mut self, now: Duration) {
        while self
            .0
            .front()
            .is_some_and(|(at, _)| *at + WINDOW_SPAN < now)
        {
            self.0.pop_front();
        }
    }

    fn median(&self) -> Option<Duration> {
        let mut latencies: Vec<Duration> = self.0.iter().map(|(_, latency)| *latency).collect();
        latencies.sort_unstable();
        latencies.get(latencies.len() / 2).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Transport::{Quic, Ssh};

    fn run(answers: impl IntoIterator<Item = (u64, u64)>) -> Vec<(usize, Transport)> {
        let mut choice = TransportChoice::default();
        let mut changes = Vec::new();
        for (second, (ssh, quic)) in answers.into_iter().enumerate() {
            let now = Duration::from_secs(second as u64);
            for (via, millis) in [(Ssh, ssh), (Quic, quic)] {
                let change = choice.on_latency(now, via, Duration::from_millis(millis));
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
    fn the_choice_does_not_flap_near_the_limit() {
        assert_eq!(run([(30, 38); 60]), []);
        let near = [(30, 30); 10].into_iter().chain([(30, 38); 60]);
        assert_eq!(run(near), [(2, Quic)]);
    }

    #[test]
    fn a_dead_quic_must_prove_itself_again() {
        let mut choice = TransportChoice::default();
        let ms = Duration::from_millis(20);
        for second in 0..5 {
            choice.on_latency(Duration::from_secs(second), Quic, ms);
        }
        assert_eq!(choice.on_quic_down(), Some(Ssh));
        assert_eq!(choice.on_quic_down(), None);
        let now = Duration::from_secs(6);
        assert_eq!(choice.on_latency(now, Quic, ms), None);
        assert_eq!(choice.on_latency(now, Quic, ms), None);
        assert_eq!(choice.on_latency(now, Quic, ms), Some(Quic));
    }
}
