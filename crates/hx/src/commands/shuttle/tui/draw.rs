use std::sync::atomic::Ordering;
use std::time::Duration;

use hx_core::human::format_size;
use hx_shuttle::transport::Transport;
use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Axis, Chart, Dataset, GraphType, Paragraph};

use super::super::plain::{clock, network_list};
use super::app::{App, GRAPH_SPAN, LatencyHistory, TunnelStatus};

const LOG_ROWS: u16 = 6;

const FIXED_ROWS: u16 = 5;

const GRAPH_ROWS: u16 = 4;

pub fn draw(frame: &mut Frame, app: &App, now: Duration) {
    let warnings = warning_lines(app);
    let warning_rows = u16::try_from(warnings.len()).unwrap_or(u16::MAX);
    let (graph, rest) = if app.details.is_some() {
        let fixed = warning_rows.saturating_add(FIXED_ROWS);
        let room = frame.area().height.saturating_sub(fixed);
        let graph = Constraint::Length((room / 3).max(GRAPH_ROWS));
        (graph, Constraint::Fill(1))
    } else {
        (Constraint::Min(GRAPH_ROWS), Constraint::Max(LOG_ROWS))
    };
    let [head, alarm, title, graph, traffic, counts, rest, keys] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(warning_rows),
        Constraint::Length(1),
        graph,
        Constraint::Length(1),
        Constraint::Length(1),
        rest,
        Constraint::Length(1),
    ])
    .areas(frame.area());

    frame.render_widget(header_line(app, now), head);
    frame.render_widget(
        Paragraph::new(network_list(&app.local).dim()).alignment(Alignment::Right),
        area_after(head, &header_line(app, now)),
    );
    frame.render_widget(Paragraph::new(warnings), alarm);
    frame.render_widget(latency_title(app), title);
    draw_graph(frame, app, now, graph);
    frame.render_widget(traffic_line(app), traffic);
    frame.render_widget(counts_line(app), counts);
    match &app.details {
        Some(details) => details.draw(frame, rest),
        None => draw_log(frame, app, rest),
    }
    frame.render_widget(
        Line::from(vec![
            " q".bold(),
            " quit   ".into(),
            "r".bold(),
            " reconnect, ssh may ask   ".into(),
            "d".bold(),
            if app.details.is_some() {
                " hide details".into()
            } else {
                " details".into()
            },
        ]),
        keys,
    );
}

fn area_after(area: Rect, line: &Line) -> Rect {
    let width = u16::try_from(line.width()).unwrap_or(u16::MAX);
    let taken = width.saturating_add(2).min(area.width);
    Rect {
        x: area.x + taken,
        width: area.width - taken,
        ..area
    }
}

fn header_line(app: &App, now: Duration) -> Line<'static> {
    let (text, color) = match app.status {
        TunnelStatus::Up if app.via == Transport::Quic => ("UP via QUIC", Color::Green),
        TunnelStatus::Up => ("UP", Color::Green),
        TunnelStatus::Silent => ("SILENT", Color::Yellow),
        TunnelStatus::Down => ("DOWN, still locked", Color::Red),
        TunnelStatus::Quitting => ("restoring the network", Color::Yellow),
    };
    Line::from(vec![
        format!(" {}   ", app.host).bold(),
        Span::styled(text, Style::new().fg(color).bold()),
        format!("   {}", clock(now)).into(),
    ])
}

fn warning_lines(app: &App) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    if let Some(why) = &app.unlocked {
        let text = format!(" UNLOCKED: traffic may leave directly: {why} ");
        lines.push(Line::from(text.white().on_red().bold()));
    }
    if app.unwatched {
        let text = " Nobody watches the lock: the root helper is gone. \
                    Quit, then run hx shuttle --unlock ";
        lines.push(Line::from(text.black().on_yellow()));
    }
    lines
}

fn millis(time: Duration) -> String {
    format!("{:.0} ms", time.as_secs_f64() * 1000.0)
}

fn latency_title(app: &App) -> Line<'static> {
    let last = |history: &LatencyHistory| history.last().map_or("-".into(), millis);
    let mut spans = vec![" latency   ".into(), "ssh ".cyan(), last(&app.ssh).into()];
    if let Some(loss) = app.loss_percent() {
        spans.extend(["   QUIC ".magenta(), last(&app.quic).into()]);
        spans.push(format!("  loss {loss}%").into());
    }
    Line::from(spans)
}

fn graph_scale(highest: f64) -> f64 {
    let mut step = 10.0;
    loop {
        for factor in [1.0, 2.0, 5.0] {
            if highest <= step * factor {
                return step * factor;
            }
        }
        step *= 10.0;
    }
}

fn draw_graph(frame: &mut Frame, app: &App, now: Duration, area: Rect) {
    let highest = app.ssh.highest().max(app.quic.highest());
    let top = graph_scale(highest.map_or(0.0, |latency| latency.as_secs_f64() * 1000.0));
    let lines = [
        (app.ssh.graph_lines(now), Color::Cyan),
        (app.quic.graph_lines(now), Color::Magenta),
    ];
    let datasets = lines
        .iter()
        .flat_map(|(lines, color)| lines.iter().map(move |line| (line, *color)))
        .map(|(line, color)| {
            Dataset::default()
                .marker(Marker::Braille)
                .graph_type(GraphType::Line)
                .style(Style::new().fg(color))
                .data(line)
        })
        .collect();
    let minutes = GRAPH_SPAN.as_secs() / 60;
    let chart = Chart::new(datasets)
        .x_axis(
            Axis::default()
                .style(Style::new().dim())
                .bounds([-GRAPH_SPAN.as_secs_f64(), 0.0])
                .labels([format!("-{minutes}m"), "now".into()]),
        )
        .y_axis(
            Axis::default()
                .style(Style::new().dim())
                .bounds([0.0, top])
                .labels([
                    format!("{:>5}", 0),
                    format!("{:>5}", top / 2.0),
                    format!("{top:>5}"),
                ]),
        );
    frame.render_widget(chart, area);
}

fn traffic_line(app: &App) -> Line<'static> {
    let (down, up) = app.rates.current();
    let total = |counter: &std::sync::atomic::AtomicU64| {
        format!("  total {}", format_size(counter.load(Ordering::Relaxed)))
    };
    let rate = |bytes| format!("{}/s", format_size(bytes));
    Line::from(vec![
        " down ".into(),
        rate(down).bold(),
        total(&app.counters.down).into(),
        "   up ".into(),
        rate(up).bold(),
        total(&app.counters.up).into(),
    ])
}

fn counts_line(app: &App) -> Line<'static> {
    let counters = &app.counters;
    Line::from(format!(
        " connections {}   dns {}   rejected udp {}  icmp {}",
        counters.connections.load(Ordering::Relaxed),
        counters.dns.load(Ordering::Relaxed),
        counters.rejected_udp.load(Ordering::Relaxed),
        counters.rejected_icmp.load(Ordering::Relaxed),
    ))
}

fn draw_log(frame: &mut Frame, app: &App, area: Rect) {
    let rows = usize::from(area.height.saturating_sub(1));
    let first = app.event_log.len().saturating_sub(rows);
    let lines = app.event_log.iter().skip(first);
    let mut text = vec![Line::default()];
    text.extend(lines.map(|(at, line)| {
        Line::from(vec![format!(" {} ", clock(*at)).dim(), line.clone().into()])
    }));
    frame.render_widget(Paragraph::new(text), area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use hx_shuttle::net::packet::FlowKey;
    use hx_shuttle::session::SessionEvent;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use std::sync::Arc;

    fn screen(app: &App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let now = Duration::from_secs(2530);
        terminal.draw(|frame| draw(frame, app, now)).unwrap();
        terminal.backend().to_string()
    }

    fn app() -> App {
        let mut app = App::new("vps.example.com".into(), Arc::default());
        app.on_event(
            Duration::from_secs(1),
            &SessionEvent::Locked {
                local: vec!["192.168.1.0/24".parse().unwrap()],
                notes: vec![],
            },
        );
        for second in 2400..2530 {
            let now = Duration::from_secs(second);
            let latency = Duration::from_millis(second % 30);
            app.on_event(now, &SessionEvent::Latency(Transport::Ssh, latency));
        }
        app.counters.down.store(3 << 20, Ordering::Relaxed);
        app
    }

    #[test]
    fn everything_is_on_the_screen() {
        let screen = screen(&app(), 80, 24);
        for part in [
            "vps.example.com   UP   00:42:10",
            "local: 192.168.1.0/24",
            "ssh 9 ms",
            "50│",
            "-5m",
            "now",
            "total 3.0 MiB",
            "connections 0",
            "00:00:01 up: only the tunnel is open",
            "q quit",
        ] {
            assert!(screen.contains(part), "{part}\n{screen}");
        }
        assert!(screen.chars().any(|c| ('⠀'..='⣿').contains(&c)));
    }

    #[test]
    fn quic_has_a_line_of_its_own() {
        let mut app = app();
        assert!(!screen(&app, 80, 24).contains("QUIC"));
        let using = SessionEvent::Using {
            via: Transport::Quic,
            why: "measured".into(),
        };
        app.on_event(Duration::from_mins(42), &using);
        let latency = Duration::from_millis(120);
        app.on_event(
            Duration::from_secs(2529),
            &SessionEvent::Latency(Transport::Quic, latency),
        );
        let screen = screen(&app, 80, 24);
        for part in ["UP via QUIC", "QUIC 120 ms  loss 0%", "200│"] {
            assert!(screen.contains(part), "{part}\n{screen}");
        }
    }

    #[test]
    fn an_open_machine_cannot_be_overlooked() {
        let mut app = app();
        app.on_event(
            Duration::ZERO,
            &SessionEvent::Unlocked("pf was disabled".into()),
        );
        app.on_event(Duration::ZERO, &SessionEvent::RootGone);
        let screen = screen(&app, 80, 24);
        assert!(screen.contains("UNLOCKED: traffic may leave directly: pf was disabled"));
        assert!(screen.contains("Nobody watches the lock"));
    }

    #[test]
    fn details_replace_the_log_and_leave_the_graph() {
        let mut app = app();
        let key = FlowKey {
            program: "198.18.0.1:40000".parse().unwrap(),
            target: "192.0.2.1:443".parse().unwrap(),
        };
        app.counters.activity.open(key, Transport::Ssh);
        app.toggle_details();
        app.on_tick(Duration::from_secs(2530));
        let details = screen(&app, 80, 24);
        for part in ["50│", "-5m", "192.0.2.1:443", "DNS lookups", "d hide"] {
            assert!(details.contains(part), "{part}\n{details}");
        }
        assert!(details.chars().any(|c| ('⠁'..='⣿').contains(&c)));
        assert!(!details.contains("only the tunnel is open"));
        app.toggle_details();
        assert!(screen(&app, 80, 24).contains("only the tunnel is open"));
    }

    #[test]
    fn a_tiny_terminal_is_no_problem() {
        let mut app = app();
        for _ in 0..2 {
            for (width, height) in [(1, 1), (10, 3), (30, 8), (300, 100)] {
                screen(&app, width, height);
            }
            app.toggle_details();
        }
    }

    #[test]
    fn the_scale_is_round() {
        for (highest, top) in [(0.0, 10.0), (10.0, 10.0), (11.0, 20.0), (51.0, 100.0)] {
            assert_eq!(graph_scale(highest), top);
        }
    }
}
