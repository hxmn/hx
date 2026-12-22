//! Plain lines about the tunnel, on stderr, and the summary at the end.
//!
//! Nothing here panics when the terminal is gone: the network must still be
//! restored.

use std::io::{self, Write};
use std::sync::atomic::Ordering;
use std::time::Duration;

use hx_core::human::format_size;
use hx_shuttle::session::{Event, Report};
use hx_shuttle::state::Health;
use hx_shuttle::stats::Latency;
use ipnet::Ipv4Net;

/// Prints what there is to say about an event, with the time since the
/// start.
pub fn print(elapsed: Duration, event: &Event) {
    if let Some(line) = line(event) {
        let _ = writeln!(io::stderr(), "{} {line}", clock(elapsed));
    }
}

pub fn note(line: &str) {
    let _ = writeln!(io::stderr(), "note: {line}");
}

/// What to say about an event, if anything.
pub fn line(event: &Event) -> Option<String> {
    Some(match event {
        Event::Connecting => "connecting".into(),
        Event::Connected => "connected; taking the lock with sudo".into(),
        Event::Locked { local, notes } => {
            let mut text = format!("up: only the tunnel is open; {}", networks(local));
            for note in notes {
                text += &format!("\nnote: {note}");
            }
            text
        }
        Event::Health(Health::Good) => "the server answers again".into(),
        Event::Health(Health::Degraded) => "the server is silent".into(),
        // `Lost` says it.
        Event::Health(Health::Dead) | Event::Latency(..) | Event::PingLost => return None,
        Event::Using { via, why } => format!("new connections use {via}: {why}"),
        Event::NoFastPath(why) => format!("only ssh is used, QUIC is not available: {why}"),
        Event::Lost(reason) => format!("down: {reason}"),
        Event::Retrying(pause) => {
            format!("still locked; reconnecting in {} s", pause.as_secs())
        }
        Event::AttemptFailed(reason) => format!("cannot connect: {reason}"),
        Event::LoggingIn => "connecting again; ssh may ask".into(),
        Event::Reconnected => "up again".into(),
        Event::LocalNetworks(local) => format!("the network has changed; {}", networks(local)),
        Event::Relocked(why) => format!("the packet filter was loaded again: {why}"),
        Event::Unlocked(why) => format!("UNLOCKED: traffic may leave directly: {why}"),
        Event::RootGone => "the root helper is gone: the lock stays, but nobody watches it; \
             run hx shuttle --unlock after quitting"
            .into(),
        Event::Quitting => "restoring the network".into(),
        Event::Restored => "the network is restored".into(),
        Event::CommandFailed(why) => format!("--exec: {why}"),
    })
}

pub fn networks(local: &[Ipv4Net]) -> String {
    if local.is_empty() {
        return "local networks are blocked".into();
    }
    let names: Vec<String> = local.iter().map(ToString::to_string).collect();
    format!("local: {}", names.join(", "))
}

pub fn summary(report: &Report) -> String {
    let bytes =
        |counter: &std::sync::atomic::AtomicU64| format_size(counter.load(Ordering::Relaxed));
    let latency = |latency: &Latency| {
        latency.summary().map(|latency| {
            format!(
                "min {}, avg {}, max {}",
                millis(latency.min),
                millis(latency.avg),
                millis(latency.max)
            )
        })
    };
    let ssh = latency(&report.latency).unwrap_or("unknown".into());
    let quic =
        latency(&report.fast_latency).map_or(String::new(), |quic| format!("Over QUIC {quic}\n"));
    format!(
        "Duration  {}\nDown      {}\nUp        {}\nLatency   {ssh}\n{quic}Outages   {}\n",
        clock(report.duration),
        bytes(&report.counters.down),
        bytes(&report.counters.up),
        report.outages,
    )
}

/// `01:02:03`
pub fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    format!("{hours:02}:{minutes:02}:{:02}", seconds % 60)
}

fn millis(time: Duration) -> String {
    format!("{:.0} ms", time.as_secs_f64() * 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hx_shuttle::choice::Transport;
    use hx_shuttle::session::Ending;

    #[test]
    fn event_lines() {
        let locked = |local: &[&str]| Event::Locked {
            local: local.iter().map(|net| net.parse().unwrap()).collect(),
            notes: vec![],
        };
        for (event, expected) in [
            (
                locked(&[]),
                "up: only the tunnel is open; local networks are blocked",
            ),
            (
                locked(&["10.0.0.0/8", "192.168.1.0/24"]),
                "up: only the tunnel is open; local: 10.0.0.0/8, 192.168.1.0/24",
            ),
            (
                Event::Retrying(Duration::from_secs(4)),
                "still locked; reconnecting in 4 s",
            ),
        ] {
            assert_eq!(line(&event).as_deref(), Some(expected));
        }
        assert_eq!(line(&Event::Latency(Transport::Ssh, Duration::ZERO)), None);
    }

    #[test]
    fn summary_text() {
        let mut latency = Latency::default();
        latency.add(Duration::from_micros(21_400));
        let report = Report {
            ending: Ending::Quit,
            duration: Duration::from_secs(2530),
            counters: Default::default(),
            latency,
            fast_latency: Latency::default(),
            outages: 2,
        };
        report.counters.down.store(2048, Ordering::Relaxed);
        assert_eq!(
            summary(&report),
            format!(
                "Duration  00:42:10\nDown      {}\nUp        {}\n\
                 Latency   min 21 ms, avg 21 ms, max 21 ms\nOutages   2\n",
                format_size(2048),
                format_size(0)
            )
        );
    }
}
