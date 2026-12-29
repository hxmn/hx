use std::cmp::Reverse;
use std::collections::HashMap;
use std::time::Duration;

use hx_core::human::format_size;
use hx_shuttle::activity::{ConnectionSnapshot, ConnectionState, DnsAnswer, Lookup, Snapshot};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::widgets::{Cell, Row, Table};

use super::super::plain::clock;
use super::app::Rates;

const WIDE_COLUMNS: u16 = 110;

const HEADER_ROWS: u16 = 2;

#[derive(Default)]
pub struct Details {
    connections: Vec<(ConnectionSnapshot, u64)>,
    lookups: Vec<(Duration, Lookup)>,
    rates: HashMap<u64, Rates>,
}

impl Details {
    pub fn update(&mut self, now: Duration, snapshot: Snapshot) {
        let mut before = std::mem::take(&mut self.rates);
        self.connections.clear();
        for connection in snapshot.connections {
            let mut rates = before.remove(&connection.id).unwrap_or_default();
            rates.add(now, connection.down, connection.up);
            let (down, up) = rates.current();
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
        let wide = area.width >= WIDE_COLUMNS;
        let shown =
            usize::from(area.height.saturating_sub(HEADER_ROWS)).min(self.connections.len());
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
        let rows = self
            .connections
            .iter()
            .take(shown)
            .map(|(connection, rate)| {
                let name = connection
                    .name
                    .clone()
                    .unwrap_or(connection.target.ip().to_string());
                let mut cells = vec![
                    Cell::from(format!(" {name}:{}", connection.target.port())),
                    connection.via.to_string().into(),
                    state_cell(connection),
                    format!("{}/s", format_size(*rate)).into(),
                    format_size(connection.down).into(),
                    format_size(connection.up).into(),
                ];
                if wide {
                    cells.push(connection.target.ip().to_string().into());
                    cells.push(connection.port.to_string().into());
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
                lookup.record_type.clone().into(),
                format!("{} ms", lookup.took.as_millis()).into(),
                answer_cell(&lookup.answer),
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

fn state_cell(connection: &ConnectionSnapshot) -> Cell<'static> {
    match connection.state {
        ConnectionState::Open => clock(connection.age).into(),
        ConnectionState::Connecting => Cell::from("connecting").yellow(),
        ConnectionState::Refused => Cell::from("refused").red(),
        ConnectionState::Unreachable => Cell::from("unreachable").red(),
        ConnectionState::Closed => Cell::from("closed").dim(),
    }
}

fn answer_cell(answer: &DnsAnswer) -> Cell<'static> {
    let (text, color) = match answer {
        DnsAnswer::Addresses(addresses) => {
            let addresses: Vec<String> = addresses.iter().map(ToString::to_string).collect();
            return addresses.join(", ").into();
        }
        DnsAnswer::Records(0) => ("no records".into(), Color::Yellow),
        DnsAnswer::Records(1) => return "1 record".into(),
        DnsAnswer::Records(count) => return format!("{count} records").into(),
        DnsAnswer::NoSuchName => ("no such name".into(), Color::Yellow),
        DnsAnswer::Error(2) => ("the resolver failed".into(), Color::Red),
        DnsAnswer::Error(5) => ("refused".into(), Color::Red),
        DnsAnswer::Error(code) => (format!("error {code}"), Color::Red),
        DnsAnswer::Missing => ("no answer".into(), Color::Red),
    };
    Cell::from(text).style(Style::new().fg(color))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hx_shuttle::transport::Transport;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use std::time::Instant;

    fn connection(
        id: u64,
        name: Option<&str>,
        state: ConnectionState,
        down: u64,
    ) -> ConnectionSnapshot {
        ConnectionSnapshot {
            id,
            port: 40000 + u16::try_from(id).unwrap(),
            target: format!("192.0.2.{id}:443").parse().unwrap(),
            name: name.map(String::from),
            via: Transport::Quic,
            state,
            age: Duration::from_secs(75),
            up: 0,
            down,
        }
    }

    fn details() -> Details {
        let mut details = Details::default();
        for second in [99, 100] {
            let loaded = (second - 99) * 2048;
            let connections = vec![
                connection(1, Some("busy.example"), ConnectionState::Open, loaded),
                connection(2, None, ConnectionState::Refused, 0),
                connection(3, None, ConnectionState::Connecting, 0),
            ];
            let lookup = |name: &str, answer| Lookup {
                name: name.into(),
                record_type: "AAAA".into(),
                answer,
                took: Duration::from_millis(31),
                end: Instant::now(),
            };
            let address = "192.0.2.1".parse().unwrap();
            let lookups = vec![
                lookup("busy.example", DnsAnswer::Addresses(vec![address])),
                lookup("typo.example", DnsAnswer::NoSuchName),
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
            connections.map(|(connection, _)| connection.id).collect()
        };
        let mut details = details();
        assert_eq!(ids(&details), [1, 3, 2]);
        assert_eq!(details.connections[0].1, 2048);
        assert_eq!(details.lookups[0].1.name, "typo.example");
        details.update(Duration::from_secs(101), Snapshot::default());
        assert!(details.rates.is_empty());
    }

    #[test]
    fn the_pane_shows_connections_and_lookups() {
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
