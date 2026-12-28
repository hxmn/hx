mod app;
mod details;
mod draw;

use std::io::{self, Stderr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hx_shuttle::session::{SessionCommand, SessionEvent};
use hx_shuttle::statistics::Counters;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{self, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use tokio::sync::mpsc::error::TryRecvError;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use super::live::Interrupted;
use super::plain;
use app::App;

const POLL_INTERVAL: Duration = Duration::from_millis(50);

const DRAW_INTERVAL: Duration = Duration::from_millis(250);

struct Screen(Terminal<CrosstermBackend<Stderr>>);

impl Screen {
    fn open() -> io::Result<Self> {
        enable_raw_mode()?;
        let entered = execute!(io::stderr(), EnterAlternateScreen);
        let terminal = entered.and_then(|()| Terminal::new(CrosstermBackend::new(io::stderr())));
        terminal.map(Self).inspect_err(|_| close())
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = self.0.show_cursor();
        close();
    }
}

fn close() {
    let _ = execute!(io::stderr(), LeaveAlternateScreen);
    let _ = disable_raw_mode();
}

/// Everything the screen needs from outside.
pub struct Display {
    pub host: String,
    pub counters: Arc<Counters>,
    pub events: UnboundedReceiver<SessionEvent>,
    pub commands: UnboundedSender<SessionCommand>,
    pub interrupted: Interrupted,
    pub start: Instant,
}

/// Prints lines until the lock is on, since ssh and sudo may ask until then.
/// After that it shows the screen, until the session has ended.
pub fn show(mut show: Display) {
    let mut app = App::new(show.host.clone(), Arc::clone(&show.counters));
    loop {
        let Some(event) = show.events.blocking_recv() else {
            return;
        };
        let now = show.start.elapsed();
        app.on_event(now, &event);
        if matches!(event, SessionEvent::Locked { .. }) {
            break;
        }
        plain::print_event(now, &event);
    }
    if show.run_screen(&mut app).is_err() {
        while let Some(event) = show.events.blocking_recv() {
            plain::print_event(show.start.elapsed(), &event);
        }
    }
}

#[derive(PartialEq)]
enum LoginStep {
    No,
    Wanted,
    Running,
}

impl Display {
    fn run_screen(&mut self, app: &mut App) -> io::Result<()> {
        let mut screen = Some(Screen::open()?);
        let mut login = LoginStep::No;
        let mut drawn: Option<Instant> = None;
        loop {
            loop {
                let event = match self.events.try_recv() {
                    Ok(event) => event,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(()),
                };
                app.on_event(self.start.elapsed(), &event);
                match event {
                    SessionEvent::LoggingIn => login = LoginStep::Running,
                    SessionEvent::AttemptFailed(_) | SessionEvent::Reconnected
                        if login == LoginStep::Running =>
                    {
                        login = LoginStep::No;
                    }
                    _ => {}
                }
            }
            if login != LoginStep::No {
                std::thread::sleep(POLL_INTERVAL);
                continue;
            }
            let open = match &mut screen {
                Some(screen) => screen,
                None => {
                    drawn = None;
                    screen.insert(Screen::open()?)
                }
            };
            if drawn.is_none_or(|at| at.elapsed() >= DRAW_INTERVAL) {
                let now = self.start.elapsed();
                app.on_tick(now);
                open.0.draw(|frame| draw::draw(frame, app, now))?;
                drawn = Some(Instant::now());
            }
            if event::poll(POLL_INTERVAL)? {
                match event::read()? {
                    event::Event::Key(key) if key.kind != KeyEventKind::Release => {
                        drawn = None;
                        if self.on_key(app, key.code, key.modifiers) {
                            // ssh reads the password from the terminal itself: docs/adrs/ADR-0009-shuttle-tunnel-and-lock.md
                            screen = None;
                            login = LoginStep::Wanted;
                            let _ = self.commands.send(SessionCommand::Login);
                        }
                    }
                    event::Event::Resize(..) => drawn = None,
                    _ => {}
                }
            }
        }
    }

    fn on_key(&self, app: &mut App, code: KeyCode, modifiers: KeyModifiers) -> bool {
        match code {
            KeyCode::Char('c') if modifiers.contains(KeyModifiers::CONTROL) => {
                self.interrupted.set();
                let _ = self.commands.send(SessionCommand::Quit);
            }
            KeyCode::Char('q') => {
                let _ = self.commands.send(SessionCommand::Quit);
            }
            KeyCode::Char('d') => app.toggle_details(),
            KeyCode::Char('r') => return true,
            _ => {}
        }
        false
    }
}
