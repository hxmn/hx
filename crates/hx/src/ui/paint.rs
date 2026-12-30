//! Colours, for commands whose results are a picture (ADR-0016).

use std::io::{self, IsTerminal};

use anstyle::{AnsiColor, Color, Effects, Style};

/// What a piece of text means. The terminal's theme decides how it looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Strong,
    Dim,
    Accent,
    Good,
    Attention,
    Bad,
}

#[derive(Debug, Clone, Copy)]
pub struct Paint {
    is_colored: bool,
}

impl Paint {
    pub fn new(is_colored: bool) -> Self {
        Self { is_colored }
    }

    /// Colours for stdout, unless the user or the terminal does not want them.
    pub fn for_stdout(no_color: bool) -> Self {
        let is_set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
        let is_dumb = std::env::var_os("TERM").is_some_and(|term| term == "dumb");
        Self::new(!no_color && !is_set("NO_COLOR") && !is_dumb && io::stdout().is_terminal())
    }

    pub fn is_colored(self) -> bool {
        self.is_colored
    }

    pub fn apply(self, tone: Tone, text: &str) -> String {
        if !self.is_colored || text.is_empty() {
            return text.to_string();
        }
        let color = |color: AnsiColor| Style::new().fg_color(Some(Color::Ansi(color)));
        let style = match tone {
            Tone::Strong => Style::new().effects(Effects::BOLD),
            Tone::Dim => Style::new().effects(Effects::DIMMED),
            Tone::Accent => color(AnsiColor::Cyan),
            Tone::Good => color(AnsiColor::Green),
            Tone::Attention => color(AnsiColor::Yellow),
            Tone::Bad => color(AnsiColor::Red).effects(Effects::BOLD),
        };
        format!("{style}{text}{style:#}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_colors_text_stays_as_it_is() {
        assert_eq!(Paint::new(false).apply(Tone::Bad, "x"), "x");
        assert_eq!(Paint::new(true).apply(Tone::Bad, ""), "");
    }

    #[test]
    fn a_color_ends_with_the_text() {
        let text = Paint::new(true).apply(Tone::Good, "x");
        assert_eq!(text, "\u{1b}[32mx\u{1b}[0m");
    }
}
