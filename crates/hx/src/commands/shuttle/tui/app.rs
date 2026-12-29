use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use hx_shuttle::session::SessionEvent;
use hx_shuttle::statistics::Counters;
use hx_shuttle::transport::Transport;
use hx_shuttle::watchdog::Health;
use ipnet::Ipv4Net;

use super::super::plain;
use super::details::Details;

/// How far the graph reaches back.
pub const GRAPH_SPAN: Duration = Duration::from_secs(300);

const MIN_GAP: Duration = Duration::from_millis(2500);

const RATE_SPAN: Duration = Duration::from_secs(2);

const LOG_LINES: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TunnelStatus {
    Up,
    /// No answer for some seconds.
    Silent,
    Down,
    Quitting,
}

pub struct App {
    pub host: String,
    pub counters: Arc<Counters>,
    pub status: TunnelStatus,
    /// Why the packet filter is off, while it is.
    pub unlocked: Option<String>,
    /// The root helper is gone, so nobody watches the filter.
    pub unwatched: bool,
    pub local: Vec<Ipv4Net>,
    /// The way new connections take.
    pub via: Transport,
    pub ssh: LatencyHistory,
    pub quic: LatencyHistory,
    /// Lost pings over QUIC, and when.
    pub lost: VecDeque<Duration>,
    pub rates: Rates,
    pub event_log: VecDeque<(Duration, String)>,
    /// Shown instead of the log, while there.
    pub details: Option<Details>,
}

impl App {
    pub fn new(host: String, counters: Arc<Counters>) -> Self {
        Self {
            host,
            counters,
            status: TunnelStatus::Down,
            unlocked: None,
            unwatched: false,
            local: Vec::new(),
            via: Transport::Ssh,
            ssh: LatencyHistory::default(),
            quic: LatencyHistory::default(),
            lost: VecDeque::new(),
            rates: Rates::default(),
            event_log: VecDeque::new(),
            details: None,
        }
    }

    pub fn on_event(&mut self, now: Duration, event: &SessionEvent) {
        match event {
            SessionEvent::Locked { local, .. } => {
                self.status = TunnelStatus::Up;
                self.local.clone_from(local);
            }
            SessionEvent::Reconnected | SessionEvent::Health(Health::Good) => {
                self.status = TunnelStatus::Up;
            }
            SessionEvent::Health(Health::Degraded) => self.status = TunnelStatus::Silent,
            SessionEvent::Health(Health::Dead)
            | SessionEvent::Lost(_)
            | SessionEvent::LoggingIn => {
                self.status = TunnelStatus::Down;
                self.via = Transport::Ssh;
            }
            SessionEvent::Latency(Transport::Ssh, latency) => self.ssh.add(now, *latency),
            SessionEvent::Latency(Transport::Quic, latency) => self.quic.add(now, *latency),
            SessionEvent::PingLost => self.lost.push_back(now),
            SessionEvent::Using { via, .. } => self.via = *via,
            SessionEvent::LocalNetworks(local) => self.local.clone_from(local),
            SessionEvent::Relocked(_) => self.unlocked = None,
            SessionEvent::Unlocked(why) => self.unlocked = Some(why.clone()),
            SessionEvent::RootGone => self.unwatched = true,
            SessionEvent::Quitting => self.status = TunnelStatus::Quitting,
            SessionEvent::Connecting
            | SessionEvent::Connected
            | SessionEvent::Retrying(_)
            | SessionEvent::AttemptFailed(_)
            | SessionEvent::Restored
            | SessionEvent::NoFastPath(_)
            | SessionEvent::CommandFailed(_) => {}
        }
        for line in plain::event_line(event)
            .iter()
            .flat_map(|text| text.lines())
        {
            self.event_log.push_back((now, line.to_string()));
        }
        while self.event_log.len() > LOG_LINES {
            self.event_log.pop_front();
        }
    }

    /// Reads the counters. Called before each drawing.
    pub fn on_tick(&mut self, now: Duration) {
        let down = self.counters.down.load(Ordering::Relaxed);
        let up = self.counters.up.load(Ordering::Relaxed);
        self.rates.add(now, down, up);
        self.ssh.drop_old(now);
        self.quic.drop_old(now);
        while self.lost.front().is_some_and(|at| *at + GRAPH_SPAN < now) {
            self.lost.pop_front();
        }
        if let Some(details) = &mut self.details {
            details.update(now, self.counters.activity.snapshot());
        }
    }

    pub fn toggle_details(&mut self) {
        self.details = match self.details {
            Some(_) => None,
            None => Some(Details::default()),
        };
    }

    /// The share of pings over QUIC that were lost, in percent.
    pub fn loss_percent(&self) -> Option<usize> {
        let answered = self.quic.0.len();
        let sent = answered + self.lost.len();
        (sent > 0).then(|| self.lost.len() * 100 / sent)
    }
}

/// Latencies of the last minutes.
#[derive(Debug, Default)]
pub struct LatencyHistory(VecDeque<(Duration, Duration)>);

impl LatencyHistory {
    fn add(&mut self, now: Duration, latency: Duration) {
        self.0.push_back((now, latency));
    }

    fn drop_old(&mut self, now: Duration) {
        while self.0.front().is_some_and(|(at, _)| *at + GRAPH_SPAN < now) {
            self.0.pop_front();
        }
    }

    pub fn last(&self) -> Option<Duration> {
        self.0.back().map(|(_, latency)| *latency)
    }

    pub fn highest(&self) -> Option<Duration> {
        self.0.iter().map(|(_, latency)| *latency).max()
    }

    /// Lines for the graph, broken where answers are missing: seconds before
    /// `now`, as negative numbers, and milliseconds.
    pub fn graph_lines(&self, now: Duration) -> Vec<Vec<(f64, f64)>> {
        let mut lines: Vec<Vec<(f64, f64)>> = Vec::new();
        let mut previous: Option<Duration> = None;
        for (at, latency) in &self.0 {
            let point = (
                at.as_secs_f64() - now.as_secs_f64(),
                latency.as_secs_f64() * 1000.0,
            );
            match lines.last_mut() {
                Some(line) if previous.is_some_and(|before| *at < before + MIN_GAP) => {
                    line.push(point);
                }
                _ => lines.push(vec![point]),
            }
            previous = Some(*at);
        }
        lines
    }
}

/// Bytes per second, from totals read now and then.
#[derive(Debug, Default)]
pub struct Rates(VecDeque<(Duration, u64, u64)>);

impl Rates {
    pub fn add(&mut self, now: Duration, down: u64, up: u64) {
        self.0.push_back((now, down, up));
        while self.0.get(1).is_some_and(|(at, ..)| *at + RATE_SPAN <= now) {
            self.0.pop_front();
        }
    }

    /// Down and up.
    pub fn current(&self) -> (u64, u64) {
        let (Some(first), Some(last)) = (self.0.front(), self.0.back()) else {
            return (0, 0);
        };
        let nanos = last.0.saturating_sub(first.0).as_nanos();
        let rate = |from: u64, to: u64| {
            let bytes = u128::from(to.saturating_sub(from));
            let rate = (bytes * 1_000_000_000).checked_div(nanos).unwrap_or(0);
            u64::try_from(rate).unwrap_or(u64::MAX)
        };
        (rate(first.1, last.1), rate(first.2, last.2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    fn app() -> App {
        App::new("vps".into(), Arc::default())
    }

    #[test]
    fn events_change_the_status() {
        let mut app = app();
        let locked = SessionEvent::Locked {
            local: vec!["10.0.0.0/8".parse().unwrap()],
            notes: vec!["one".into()],
        };
        for (event, status) in [
            (locked, TunnelStatus::Up),
            (SessionEvent::Health(Health::Degraded), TunnelStatus::Silent),
            (SessionEvent::Health(Health::Good), TunnelStatus::Up),
            (SessionEvent::Lost("ssh ended".into()), TunnelStatus::Down),
            (SessionEvent::Retrying(at(1000)), TunnelStatus::Down),
            (SessionEvent::Reconnected, TunnelStatus::Up),
            (SessionEvent::Quitting, TunnelStatus::Quitting),
        ] {
            app.on_event(at(0), &event);
            assert_eq!(app.status, status, "{event:?}");
        }
        assert_eq!(app.local.len(), 1);
        assert_eq!(app.event_log[1].1, "note: one");
    }

    #[test]
    fn a_missing_filter_is_remembered_until_it_is_back() {
        let mut app = app();
        app.on_event(at(0), &SessionEvent::Unlocked("gone".into()));
        app.on_event(at(0), &SessionEvent::Reconnected);
        assert_eq!(app.unlocked.as_deref(), Some("gone"));
        app.on_event(at(0), &SessionEvent::Relocked("back".into()));
        assert_eq!(app.unlocked, None);
    }

    #[test]
    fn lost_pings_are_counted() {
        let mut app = app();
        assert_eq!(app.loss_percent(), None);
        for _ in 0..3 {
            app.on_event(at(0), &SessionEvent::Latency(Transport::Quic, at(20)));
        }
        app.on_event(at(0), &SessionEvent::PingLost);
        assert_eq!(app.loss_percent(), Some(25));
    }

    #[test]
    fn missing_answers_break_the_line() {
        let mut history = LatencyHistory::default();
        for second in [0, 1, 2, 6, 7] {
            history.add(at(second * 1000), at(20));
        }
        let lines = history.graph_lines(at(10_000));
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1], [(-4.0, 20.0), (-3.0, 20.0)]);
        history.drop_old(GRAPH_SPAN + at(2500));
        assert_eq!(history.graph_lines(at(10_000)).len(), 1);
    }

    #[test]
    fn rates_follow_the_last_seconds() {
        let mut rates = Rates::default();
        assert_eq!(rates.current(), (0, 0));
        for tick in 0..=20 {
            rates.add(at(tick * 500), tick * 1000, 0);
        }
        assert_eq!(rates.current(), (2000, 0));
        for tick in 21..30 {
            rates.add(at(tick * 500), 20_000, 0);
        }
        assert_eq!(rates.current(), (0, 0));
    }
}
