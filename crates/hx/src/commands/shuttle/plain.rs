use std::io::{self, Write};
use std::sync::atomic::Ordering;
use std::time::Duration;

use hx_core::human::format_size;
use hx_shuttle::session::{SessionEvent, SessionReport};
use hx_shuttle::statistics::LatencyTotals;
use hx_shuttle::watchdog::Health;
use ipnet::Ipv4Net;

/// Prints what there is to say about an event, with the time since the
/// start.
pub fn print_event(elapsed: Duration, event: &SessionEvent) {
    if let Some(line) = event_line(event) {
        let _ = writeln!(io::stderr(), "{} {line}", clock(elapsed));
    }
}

pub fn print_note(line: &str) {
    let _ = writeln!(io::stderr(), "note: {line}");
}

/// What to say about an event, if anything.
pub fn event_line(event: &SessionEvent) -> Option<String> {
    Some(match event {
        SessionEvent::Connecting => "connecting".into(),
        SessionEvent::Connected => "connected; taking the lock with sudo".into(),
        SessionEvent::Locked { local, notes } => {
            let mut text = format!("up: only the tunnel is open; {}", network_list(local));
            for note in notes {
                text += "\nnote: ";
                text += note;
            }
            text
        }
        SessionEvent::Health(Health::Good) => "the server answers again".into(),
        SessionEvent::Health(Health::Degraded) => "the server is silent".into(),
        SessionEvent::Health(Health::Dead) | SessionEvent::Latency(..) | SessionEvent::PingLost => {
            return None;
        }
        SessionEvent::Using { via, why } => format!("new connections use {via}: {why}"),
        SessionEvent::NoFastPath(why) => format!("only ssh is used, QUIC is not available: {why}"),
        SessionEvent::Lost(reason) => format!("down: {reason}"),
        SessionEvent::Retrying(pause) => {
            format!("still locked; reconnecting in {} s", pause.as_secs())
        }
        SessionEvent::AttemptFailed(reason) => format!("cannot connect: {reason}"),
        SessionEvent::LoggingIn => "connecting again; ssh may ask".into(),
        SessionEvent::Reconnected => "up again".into(),
        SessionEvent::LocalNetworks(local) => {
            format!("the network has changed; {}", network_list(local))
        }
        SessionEvent::Relocked(why) => format!("the packet filter was loaded again: {why}"),
        SessionEvent::Unlocked(why) => format!("UNLOCKED: traffic may leave directly: {why}"),
        SessionEvent::RootGone => {
            "the root helper is gone: the lock stays, but nobody watches it; \
             run hx shuttle --unlock after quitting"
                .into()
        }
        SessionEvent::Quitting => "restoring the network".into(),
        SessionEvent::Restored => "the network is restored".into(),
        SessionEvent::CommandFailed(why) => format!("--exec: {why}"),
    })
}

pub fn network_list(local: &[Ipv4Net]) -> String {
    if local.is_empty() {
        return "local networks are blocked".into();
    }
    let names: Vec<String> = local.iter().map(ToString::to_string).collect();
    format!("local: {}", names.join(", "))
}

pub fn summary_text(report: &SessionReport) -> String {
    let bytes =
        |counter: &std::sync::atomic::AtomicU64| format_size(counter.load(Ordering::Relaxed));
    let latency = |latency: &LatencyTotals| {
        latency.summary().map(|latency| {
            format!(
                "min {}, avg {}, max {}",
                millis(latency.min),
                millis(latency.average),
                millis(latency.max)
            )
        })
    };
    let ssh = latency(&report.ssh_latency).unwrap_or("unknown".into());
    let quic =
        latency(&report.quic_latency).map_or(String::new(), |quic| format!("Over QUIC {quic}\n"));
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
    use hx_shuttle::session::Ending;
    use hx_shuttle::transport::Transport;
    use std::sync::Arc;

    #[test]
    fn each_event_has_its_line() {
        let locked = |local: &[&str]| SessionEvent::Locked {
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
                SessionEvent::Retrying(Duration::from_secs(4)),
                "still locked; reconnecting in 4 s",
            ),
        ] {
            assert_eq!(event_line(&event).as_deref(), Some(expected));
        }
        assert_eq!(
            event_line(&SessionEvent::Latency(Transport::Ssh, Duration::ZERO)),
            None
        );
    }

    #[test]
    fn the_summary_names_every_value() {
        let mut latency = LatencyTotals::default();
        latency.add(Duration::from_micros(21_400));
        let report = SessionReport {
            ending: Ending::Quit,
            duration: Duration::from_secs(2530),
            counters: Arc::default(),
            ssh_latency: latency,
            quic_latency: LatencyTotals::default(),
            outages: 2,
        };
        report.counters.down.store(2048, Ordering::Relaxed);
        assert_eq!(
            summary_text(&report),
            format!(
                "Duration  00:42:10\nDown      {}\nUp        {}\n\
                 Latency   min 21 ms, avg 21 ms, max 21 ms\nOutages   2\n",
                format_size(2048),
                format_size(0)
            )
        );
    }
}
