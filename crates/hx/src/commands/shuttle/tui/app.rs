//! What the screen shows: the events so far, latencies and rates. Time is
//! passed in, as the time since the start.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use hx_shuttle::choice::Transport;
use hx_shuttle::session::Event;
use hx_shuttle::state::Health;
use hx_shuttle::stats::Counters;
use ipnet::Ipv4Net;

use super::super::plain;
use super::details::Details;

/// How far the graph reaches back.
pub const SPAN: Duration = Duration::from_secs(300);

/// Pings go out every second. A longer pause between two answers is a gap in
/// the graph.
const GAP: Duration = Duration::from_millis(2500);

/// Rates are averages over this time.
const RATE_SPAN: Duration = Duration::from_secs(2);

/// Lines of the log that are kept.
const LOG_LINES: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Up,
    /// No answer for some seconds.
    Silent,
    Down,
    Quitting,
}

pub struct App {
    pub host: String,
    pub counters: Arc<Counters>,
    pub status: Status,
    /// Why the packet filter is off, while it is.
    pub unlocked: Option<String>,
    /// The root helper is gone, so nobody watches the filter.
    pub unwatched: bool,
    pub local: Vec<Ipv4Net>,
    /// The way new connections take.
    pub via: Transport,
    pub ssh: History,
    pub quic: History,
    /// Lost pings over QUIC, and when.
    pub lost: VecDeque<Duration>,
    pub rates: Rates,
    pub log: VecDeque<(Duration, String)>,
    /// Shown instead of the log, while there.
    pub details: Option<Details>,
}

impl App {
    pub fn new(host: String, counters: Arc<Counters>) -> Self {
        Self {
            host,
            counters,
            status: Status::Down,
            unlocked: None,
            unwatched: false,
            local: Vec::new(),
            via: Transport::Ssh,
            ssh: History::default(),
            quic: History::default(),
            lost: VecDeque::new(),
            rates: Rates::default(),
            log: VecDeque::new(),
            details: None,
        }
    }

    pub fn event(&mut self, now: Duration, event: &Event) {
        match event {
            Event::Locked { local, .. } => {
                self.status = Status::Up;
                self.local.clone_from(local);
            }
            Event::Reconnected | Event::Health(Health::Good) => self.status = Status::Up,
            Event::Health(Health::Degraded) => self.status = Status::Silent,
            Event::Health(Health::Dead) | Event::Lost(_) | Event::LoggingIn => {
                self.status = Status::Down;
                self.via = Transport::Ssh;
            }
            Event::Latency(Transport::Ssh, latency) => self.ssh.add(now, *latency),
            Event::Latency(Transport::Quic, latency) => self.quic.add(now, *latency),
            Event::PingLost => self.lost.push_back(now),
            Event::Using { via, .. } => self.via = *via,
            Event::LocalNetworks(local) => self.local.clone_from(local),
            Event::Relocked(_) => self.unlocked = None,
            Event::Unlocked(why) => self.unlocked = Some(why.clone()),
            Event::RootGone => self.unwatched = true,
            Event::Quitting => self.status = Status::Quitting,
            Event::Connecting
            | Event::Connected
            | Event::Retrying(_)
            | Event::AttemptFailed(_)
            | Event::Restored
            | Event::NoFastPath(_)
            | Event::CommandFailed(_) => {}
        }
        for line in plain::line(event).iter().flat_map(|text| text.lines()) {
            self.log.push_back((now, line.to_string()));
        }
        while self.log.len() > LOG_LINES {
            self.log.pop_front();
        }
    }

    /// Reads the counters. Called before each drawing.
    pub fn tick(&mut self, now: Duration) {
        let down = self.counters.down.load(Ordering::Relaxed);
        let up = self.counters.up.load(Ordering::Relaxed);
        self.rates.add(now, down, up);
        self.ssh.forget(now);
        self.quic.forget(now);
        while self.lost.front().is_some_and(|at| *at + SPAN < now) {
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
    pub fn loss(&self) -> Option<usize> {
        let answered = self.quic.0.len();
        let sent = answered + self.lost.len();
        (sent > 0).then(|| self.lost.len() * 100 / sent)
    }
}

/// Latencies of the last minutes.
#[derive(Debug, Default)]
pub struct History(VecDeque<(Duration, Duration)>);

impl History {
    fn add(&mut self, now: Duration, latency: Duration) {
        self.0.push_back((now, latency));
    }

    fn forget(&mut self, now: Duration) {
        while self.0.front().is_some_and(|(at, _)| *at + SPAN < now) {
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
    pub fn lines(&self, now: Duration) -> Vec<Vec<(f64, f64)>> {
        let mut lines: Vec<Vec<(f64, f64)>> = Vec::new();
        let mut previous: Option<Duration> = None;
        for (at, latency) in &self.0 {
            let point = (
                at.as_secs_f64() - now.as_secs_f64(),
                latency.as_secs_f64() * 1000.0,
            );
            match lines.last_mut() {
                Some(line) if previous.is_some_and(|before| *at < before + GAP) => line.push(point),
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
        // The oldest one stays until the next one is old enough.
        while self.0.get(1).is_some_and(|(at, ..)| *at + RATE_SPAN <= now) {
            self.0.pop_front();
        }
    }

    /// Down and up.
    pub fn now(&self) -> (u64, u64) {
        let (Some(first), Some(last)) = (self.0.front(), self.0.back()) else {
            return (0, 0);
        };
        let seconds = last.0.saturating_sub(first.0).as_secs_f64();
        if seconds == 0.0 {
            return (0, 0);
        }
        let rate = |from: u64, to: u64| (to.saturating_sub(from) as f64 / seconds) as u64;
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
        let locked = Event::Locked {
            local: vec!["10.0.0.0/8".parse().unwrap()],
            notes: vec!["one".into()],
        };
        for (event, status) in [
            (locked, Status::Up),
            (Event::Health(Health::Degraded), Status::Silent),
            (Event::Health(Health::Good), Status::Up),
            (Event::Lost("ssh ended".into()), Status::Down),
            (Event::Retrying(at(1000)), Status::Down),
            (Event::Reconnected, Status::Up),
            (Event::Quitting, Status::Quitting),
        ] {
            app.event(at(0), &event);
            assert_eq!(app.status, status, "{event:?}");
        }
        assert_eq!(app.local.len(), 1);
        assert_eq!(app.log[1].1, "note: one");
    }

    #[test]
    fn a_missing_filter_is_remembered_until_it_is_back() {
        let mut app = app();
        app.event(at(0), &Event::Unlocked("gone".into()));
        app.event(at(0), &Event::Reconnected);
        assert_eq!(app.unlocked.as_deref(), Some("gone"));
        app.event(at(0), &Event::Relocked("back".into()));
        assert_eq!(app.unlocked, None);
    }

    #[test]
    fn lost_pings_are_counted() {
        let mut app = app();
        assert_eq!(app.loss(), None);
        for _ in 0..3 {
            app.event(at(0), &Event::Latency(Transport::Quic, at(20)));
        }
        app.event(at(0), &Event::PingLost);
        assert_eq!(app.loss(), Some(25));
    }

    #[test]
    fn missing_answers_break_the_line() {
        let mut history = History::default();
        for second in [0, 1, 2, 6, 7] {
            history.add(at(second * 1000), at(20));
        }
        let lines = history.lines(at(10_000));
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1], [(-4.0, 20.0), (-3.0, 20.0)]);
        history.forget(SPAN + at(2500));
        assert_eq!(history.lines(at(10_000)).len(), 1);
    }

    #[test]
    fn rates_follow_the_last_seconds() {
        let mut rates = Rates::default();
        assert_eq!(rates.now(), (0, 0));
        for tick in 0..=20 {
            rates.add(at(tick * 500), tick * 1000, 0);
        }
        assert_eq!(rates.now(), (2000, 0));
        for tick in 21..30 {
            rates.add(at(tick * 500), 20_000, 0);
        }
        assert_eq!(rates.now(), (0, 0));
    }
}
