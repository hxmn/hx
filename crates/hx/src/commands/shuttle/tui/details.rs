//! The pane behind `d`: connections and DNS lookups one by one.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::time::Duration;

use hx_core::human::format_size;
use hx_shuttle::activity::{Answer, ConnectionInfo, Lookup, Snapshot, State};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::widgets::{Cell, Row, Table};

use super::super::plain::clock;
use super::app::Rates;

/// From this width on there is room for addresses and ports.
const WIDE: u16 = 110;

/// The rows a table needs besides its content: an empty one and the header.
const HEADER: u16 = 2;

#[derive(Default)]
pub struct Details {
    /// With bytes per second, the busiest first, then the newest.
    connections: Vec<(ConnectionInfo, u64)>,
    /// With the time since the start, the newest first.
    lookups: Vec<(Duration, Lookup)>,
    rates: HashMap<u64, Rates>,
}

impl Details {
    pub fn update(&mut self, now: Duration, snapshot: Snapshot) {
        // Rates of connections that are gone stay behind.
        let mut before = std::mem::take(&mut self.rates);
        self.connections.clear();
        for connection in snapshot.connections {
            let mut rates = before.remove(&connection.id).unwrap_or_default();
            rates.add(now, connection.down, connection.up);
            let (down, up) = rates.now();
            self.rates.insert(connection.id, rates);
            self.connections.push((connection, down + up));
        }
        self.connections
            .sort_by_key(|(connection, rate)| Reverse((*rate, connection.id)));
        let lookups = snapshot.lookups.into_iter().rev();
        self.lookups = lookups
            .map(|lookup| (now.saturating_sub(lookup.end.elapsed()), lookup))
            .collect();
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect) {
        let [connections, lookups] =
            Layout::vertical([Constraint::Fill(3), Constraint::Fill(2)]).areas(area);
        self.draw_connections(frame, connections);
        self.draw_lookups(frame, lookups);
    }

    fn draw_connections(&self, frame: &mut Frame, area: Rect) {
        let wide = area.width >= WIDE;
        let shown = usize::from(area.height.saturating_sub(HEADER)).min(self.connections.len());
        let title = match self.connections.len() {
            all if all > shown => format!(" connections, {shown} of {all}"),
            _ => " connections".into(),
        };
        let mut header = vec![title, "via".into(), "time".into()];
        header.extend(["rate", "down", "up"].map(String::from));
        let mut widths = vec![
            Constraint::Fill(1),
            Constraint::Length(4),
            Constraint::Length(11),
            Constraint::Length(12),
            Constraint::Length(10),
            Constraint::Length(10),
        ];
        if wide {
            header.extend(["address", "from port"].map(String::from));
            widths.extend([Constraint::Length(15), Constraint::Length(9)]);
        }
        let rows = self.connections.iter().take(shown).map(|(info, rate)| {
            let name = info.name.clone().unwrap_or(info.target.ip().to_string());
            let mut cells = vec![
                Cell::from(format!(" {name}:{}", info.target.port())),
                info.via.to_string().into(),
                state(info),
                format!("{}/s", format_size(*rate)).into(),
                format_size(info.down).into(),
                format_size(info.up).into(),
            ];
            if wide {
                cells.push(info.target.ip().to_string().into());
                cells.push(info.port.to_string().into());
            }
            Row::new(cells)
        });
        frame.render_widget(table(rows, widths, header), area);
    }

    fn draw_lookups(&self, frame: &mut Frame, area: Rect) {
        let rows = self.lookups.iter().map(|(at, lookup)| {
            Row::new([
                Cell::from(format!(" {}", clock(*at))).dim(),
                lookup.name.clone().into(),
                lookup.kind.clone().into(),
                format!("{} ms", lookup.took.as_millis()).into(),
                answer(&lookup.answer),
            ])
        });
        let widths = [
            Constraint::Length(9),
            Constraint::Fill(1),
            Constraint::Length(6),
            Constraint::Length(8),
            Constraint::Fill(1),
        ];
        let header = ["", "DNS lookups", "type", "took", "answer"].map(String::from);
        frame.render_widget(table(rows, widths, header), area);
    }
}

fn table<'a>(
    rows: impl IntoIterator<Item = Row<'a>>,
    widths: impl IntoIterator<Item = Constraint>,
    header: impl IntoIterator<Item = String>,
) -> Table<'a> {
    let header = Row::new(header).style(Style::new().bold()).top_margin(1);
    Table::new(rows, widths).header(header)
}

fn state(info: &ConnectionInfo) -> Cell<'static> {
    match info.state {
        State::Open => clock(info.age).into(),
        State::Connecting => Cell::from("connecting").yellow(),
        State::Refused => Cell::from("refused").red(),
        State::Unreachable => Cell::from("unreachable").red(),
        State::Closed => Cell::from("closed").dim(),
    }
}

fn answer(answer: &Answer) -> Cell<'static> {
    let (text, color) = match answer {
        Answer::Addresses(addresses) => {
            let addresses: Vec<String> = addresses.iter().map(ToString::to_string).collect();
            return addresses.join(", ").into();
        }
        Answer::Records(0) => ("no records".into(), Color::Yellow),
        Answer::Records(1) => return "1 record".into(),
        Answer::Records(count) => return format!("{count} records").into(),
        Answer::NoSuchName => ("no such name".into(), Color::Yellow),
        Answer::Error(2) => ("the resolver failed".into(), Color::Red),
        Answer::Error(5) => ("refused".into(), Color::Red),
        Answer::Error(code) => (format!("error {code}"), Color::Red),
        Answer::Missing => ("no answer".into(), Color::Red),
    };
    Cell::from(text).style(Style::new().fg(color))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hx_shuttle::choice::Transport;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use std::time::Instant;

    fn connection(id: u64, name: Option<&str>, state: State, down: u64) -> ConnectionInfo {
        ConnectionInfo {
            id,
            port: 40000 + id as u16,
            target: format!("192.0.2.{id}:443").parse().unwrap(),
            name: name.map(String::from),
            via: Transport::Quic,
            state,
            age: Duration::from_secs(75),
            up: 0,
            down,
        }
    }

    /// Two updates, a second apart: the first connection loads something.
    fn details() -> Details {
        let mut details = Details::default();
        for second in [99, 100] {
            let loaded = (second - 99) * 2048;
            let connections = vec![
                connection(1, Some("busy.example"), State::Open, loaded),
                connection(2, None, State::Refused, 0),
                connection(3, None, State::Connecting, 0),
            ];
            let lookup = |name: &str, answer| Lookup {
                name: name.into(),
                kind: "AAAA".into(),
                answer,
                took: Duration::from_millis(31),
                end: Instant::now(),
            };
            let address = "192.0.2.1".parse().unwrap();
            let lookups = vec![
                lookup("busy.example", Answer::Addresses(vec![address])),
                lookup("typo.example", Answer::NoSuchName),
            ];
            let snapshot = Snapshot {
                connections,
                lookups,
            };
            details.update(Duration::from_secs(second), snapshot);
        }
        details
    }

    fn screen(width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let details = details();
        terminal
            .draw(|frame| details.draw(frame, frame.area()))
            .unwrap();
        terminal.backend().to_string()
    }

    #[test]
    fn the_busiest_connection_comes_first_then_the_newest() {
        let ids = |details: &Details| -> Vec<u64> {
            let connections = details.connections.iter();
            connections.map(|(info, _)| info.id).collect()
        };
        let mut details = details();
        assert_eq!(ids(&details), [1, 3, 2]);
        assert_eq!(details.connections[0].1, 2048);
        assert_eq!(details.lookups[0].1.name, "typo.example");
        details.update(Duration::from_secs(101), Snapshot::default());
        assert!(details.rates.is_empty());
    }

    #[test]
    fn everything_is_in_the_pane() {
        let narrow = screen(80, 14);
        for part in [
            "busy.example:443",
            "192.0.2.2:443",
            "QUIC",
            "00:01:15",
            "refused",
            "connecting",
            "2.0 KiB/s",
            "typo.example",
            "AAAA",
            "31 ms",
            "no such name",
        ] {
            assert!(narrow.contains(part), "{part}\n{narrow}");
        }
        assert!(!narrow.contains("40001"));
        let wide = screen(120, 14);
        for part in ["address", "192.0.2.1 ", "40001"] {
            assert!(wide.contains(part), "{part}\n{wide}");
        }
    }

    #[test]
    fn hidden_connections_are_mentioned() {
        let screen = screen(80, 6);
        assert!(screen.contains("connections, 2 of 3"), "{screen}");
    }
}
