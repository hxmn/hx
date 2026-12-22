//! The screen of `hx shuttle`: a latency graph, traffic, and what happened or
//! the details of connections.
//!
//! It runs in a thread of its own, on stderr. When the terminal fails, the
//! screen is given up and the tunnel goes on.

mod app;
mod details;
mod draw;

use std::io::{self, Stderr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hx_shuttle::session::{Command, Event};
use hx_shuttle::stats::Counters;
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

/// How long a key press or an event may wait.
const POLL: Duration = Duration::from_millis(50);

/// How often the screen is drawn.
const DRAW: Duration = Duration::from_millis(250);

/// Raw mode and the alternate screen, until dropped.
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
pub struct Show {
    pub host: String,
    pub counters: Arc<Counters>,
    pub events: UnboundedReceiver<Event>,
    pub commands: UnboundedSender<Command>,
    pub interrupted: Interrupted,
    pub start: Instant,
}

/// Prints lines until the lock is on, since ssh and sudo may ask until then.
/// After that it shows the screen, until the session has ended.
pub fn show(mut show: Show) {
    let mut app = App::new(show.host.clone(), Arc::clone(&show.counters));
    loop {
        let Some(event) = show.events.blocking_recv() else {
            return;
        };
        let now = show.start.elapsed();
        app.event(now, &event);
        if matches!(event, Event::Locked { .. }) {
            break;
        }
        plain::print(now, &event);
    }
    if show.screen(&mut app).is_err() {
        // Without a screen, lines have to do.
        while let Some(event) = show.events.blocking_recv() {
            plain::print(show.start.elapsed(), &event);
        }
    }
}

/// Whether ssh has the terminal.
#[derive(PartialEq)]
enum Login {
    No,
    /// The user has asked for it.
    Wanted,
    Running,
}

impl Show {
    /// Returns when the session has ended. An error means that the terminal
    /// is of no use.
    fn screen(&mut self, app: &mut App) -> io::Result<()> {
        let mut screen = Some(Screen::open()?);
        let mut login = Login::No;
        let mut drawn: Option<Instant> = None;
        loop {
            loop {
                let event = match self.events.try_recv() {
                    Ok(event) => event,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(()),
                };
                app.event(self.start.elapsed(), &event);
                match event {
                    Event::LoggingIn => login = Login::Running,
                    Event::AttemptFailed(_) | Event::Reconnected if login == Login::Running => {
                        login = Login::No;
                    }
                    _ => {}
                }
            }
            if login != Login::No {
                std::thread::sleep(POLL);
                continue;
            }
            let open = match &mut screen {
                Some(screen) => screen,
                None => {
                    drawn = None;
                    screen.insert(Screen::open()?)
                }
            };
            if drawn.is_none_or(|at| at.elapsed() >= DRAW) {
                let now = self.start.elapsed();
                app.tick(now);
                open.0.draw(|frame| draw::draw(frame, app, now))?;
                drawn = Some(Instant::now());
            }
            if event::poll(POLL)? {
                match event::read()? {
                    event::Event::Key(key) if key.kind != KeyEventKind::Release => {
                        // It may change what is shown.
                        drawn = None;
                        if self.key(app, key.code, key.modifiers) {
                            // ssh reads the password from the terminal
                            // itself, so it must be back to normal first.
                            screen = None;
                            login = Login::Wanted;
                            let _ = self.commands.send(Command::Login);
                        }
                    }
                    event::Event::Resize(..) => drawn = None,
                    _ => {}
                }
            }
        }
    }

    /// Returns whether the user wants to log in again.
    fn key(&self, app: &mut App, code: KeyCode, modifiers: KeyModifiers) -> bool {
        match code {
            // Raw mode turns Ctrl-C into a key.
            KeyCode::Char('c') if modifiers.contains(KeyModifiers::CONTROL) => {
                self.interrupted.set();
                let _ = self.commands.send(Command::Quit);
            }
            KeyCode::Char('q') => {
                let _ = self.commands.send(Command::Quit);
            }
            KeyCode::Char('d') => app.toggle_details(),
            KeyCode::Char('r') => return true,
            _ => {}
        }
        false
    }
}
