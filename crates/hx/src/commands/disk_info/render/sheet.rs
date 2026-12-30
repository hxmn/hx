use hx_disk_info::Verdict;

use crate::ui::paint::{Paint, Tone};

const NAME_WIDTH: usize = 17;
const MAX_PATH: usize = 32;
const METER_WIDTH: usize = 24;
const CHART_HEIGHT: usize = 4;
const EIGHTHS: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// A sign that says the same as its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Good,
    Attention,
    Bad,
    Hint,
    Unknown,
}

impl Mark {
    pub fn of(verdict: Verdict) -> Self {
        match verdict {
            Verdict::Failing => Self::Bad,
            Verdict::Attention => Self::Attention,
            Verdict::Good => Self::Good,
            Verdict::Unknown => Self::Unknown,
        }
    }

    fn parts(self) -> (Tone, &'static str) {
        match self {
            Self::Good => (Tone::Good, "✔"),
            Self::Attention => (Tone::Attention, "▲"),
            Self::Bad => (Tone::Bad, "✘"),
            Self::Hint => (Tone::Accent, "•"),
            Self::Unknown => (Tone::Dim, "?"),
        }
    }
}

/// The end of a path that is too long for a column.
pub fn shorten(path: &str) -> String {
    let len = path.chars().count();
    if len <= MAX_PATH {
        return path.to_string();
    }
    let end: String = path.chars().skip(len + 1 - MAX_PATH).collect();
    format!("…{end}")
}

/// Lines that share their colours, width and columns.
pub struct Sheet {
    paint: Paint,
    width: usize,
    name_width: usize,
    lines: Vec<String>,
}

impl Sheet {
    pub fn new(paint: Paint, width: usize) -> Self {
        Self {
            paint,
            width,
            name_width: NAME_WIDTH,
            lines: Vec::new(),
        }
    }

    pub fn into_lines(self) -> Vec<String> {
        self.lines
    }

    pub fn paint(&self, tone: Tone, text: &str) -> String {
        self.paint.apply(tone, text)
    }

    pub fn mark(&self, mark: Mark) -> String {
        let (tone, sign) = mark.parts();
        self.paint(tone, sign)
    }

    pub fn blank(&mut self) {
        self.lines.push(String::new());
    }

    /// A line of its own, indented like all others.
    pub fn line(&mut self, text: &str) {
        self.lines.push(format!("  {text}").trim_end().to_string());
    }

    pub fn headline(&mut self, name: &str, mark: Mark, words: &str) {
        let (tone, sign) = mark.parts();
        let taken = 2 + name.chars().count() + sign.chars().count() + 1 + words.chars().count();
        let gap = " ".repeat(self.width.saturating_sub(taken).max(2));
        let name = self.paint(Tone::Strong, name);
        let words = self.paint(tone, &format!("{sign} {words}"));
        self.blank();
        self.line(&format!("{name}{gap}{words}"));
    }

    pub fn heading(&mut self, title: &str) {
        let taken = title.chars().count() + 3;
        let rule = "─".repeat(self.width.saturating_sub(taken));
        let title = self.paint(Tone::Strong, title);
        let rule = self.paint(Tone::Dim, &rule);
        self.blank();
        self.line(&format!("{title} {rule}"));
        self.name_width = NAME_WIDTH;
    }

    /// Makes room for `names` until the next heading.
    pub fn widen<'a>(&mut self, names: impl Iterator<Item = &'a String>) {
        let longest = names.map(|name| name.chars().count() + 2).max();
        self.name_width = longest.unwrap_or(0).max(NAME_WIDTH);
    }

    /// A name and its value.
    pub fn field(&mut self, name: &str, value: &str) {
        let width = self.name_width;
        let padded = format!("{name:<width$}");
        let gap = if padded.ends_with(' ') { "" } else { "  " };
        let name = self.paint(Tone::Dim, &padded);
        self.line(&format!("{name}{gap}{value}"));
    }

    /// A field, unless its value is not known.
    pub fn known_field(&mut self, name: &str, value: Option<impl AsRef<str>>) {
        if let Some(value) = value {
            self.field(name, value.as_ref());
        }
    }

    /// A field with a bar that is filled to `percent`.
    pub fn meter(&mut self, name: &str, percent: u64, tone: Tone, text: &str) {
        let percent = usize::try_from(percent.min(100)).unwrap_or(100);
        let filled = match percent {
            0 => 0,
            100 => METER_WIDTH,
            _ => (percent * METER_WIDTH / 100).max(1),
        };
        let full = self.paint(tone, &"█".repeat(filled));
        let empty = self.paint(Tone::Dim, &"░".repeat(METER_WIDTH - filled));
        self.field(name, &format!("{full}{empty}  {text}"));
    }

    /// Columns from the first value to the last, with 0 at the bottom. A
    /// value that is missing is a cross.
    pub fn chart(&mut self, values: &[Option<u64>], top: &str, ends: (&str, &str)) {
        let max = values.iter().flatten().max().copied().unwrap_or(0).max(1);
        let levels = (CHART_HEIGHT * 8) as u64;
        let label_width = NAME_WIDTH - 2;
        for row in (0..CHART_HEIGHT).rev() {
            let label = match row {
                0 => "0",
                _ if row == CHART_HEIGHT - 1 => top,
                _ => "",
            };
            let mut columns = String::new();
            for value in values {
                let level = value.map(|value| {
                    let level = u128::from(value) * u128::from(levels) / u128::from(max);
                    usize::try_from(level).unwrap_or(0).max(1)
                });
                match level {
                    Some(level) => {
                        let eighths = level.saturating_sub(row * 8).min(8);
                        let column = EIGHTHS.get(eighths).copied().unwrap_or(' ');
                        columns
                            .push_str(&self.paint(Tone::Accent, column.encode_utf8(&mut [0; 4])));
                    }
                    None if row == 0 => columns.push_str(&self.paint(Tone::Bad, "×")),
                    None => columns.push(' '),
                }
            }
            let label = self.paint(Tone::Dim, &format!("{label:>label_width$} │"));
            self.line(&format!("{label}{columns}"));
        }
        let (start, end) = ends;
        let gap = values.len().saturating_sub(start.len() + end.len());
        let axis = format!("{:label_width$}  {start}{}{end}", "", " ".repeat(gap));
        let axis = self.paint(Tone::Dim, &axis);
        self.line(&axis);
    }
}
