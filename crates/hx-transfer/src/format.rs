//! The formats of `--format-dir` and `--format-filename` (ADR-0018).

use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};

use chrono::{Datelike, NaiveDateTime, Timelike};

use crate::name::split_name;

/// A part of a format that stands for something else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Token {
    /// The year with four digits.
    Year,
    /// The last two digits of the year.
    ShortYear,
    /// The month, `01` to `12`.
    Month,
    /// The day of the month, `01` to `31`.
    Day,
    /// The hour, `00` to `23`.
    Hour,
    /// The minute.
    Minute,
    /// The second.
    Second,
    /// The file name without its extension.
    Name,
    /// The extension without the dot.
    Extension,
}

impl Token {
    /// Every token, in the order help and errors list them.
    pub const ALL: [Token; 9] = [
        Token::Year,
        Token::ShortYear,
        Token::Month,
        Token::Day,
        Token::Hour,
        Token::Minute,
        Token::Second,
        Token::Name,
        Token::Extension,
    ];

    /// How the token is written in a format, with the percent sign.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Token::Year => "%YYYY",
            Token::ShortYear => "%YY",
            Token::Month => "%MM",
            Token::Day => "%DD",
            Token::Hour => "%HH",
            Token::Minute => "%mm",
            Token::Second => "%ss",
            Token::Name => "%name",
            Token::Extension => "%ext",
        }
    }

    fn is_date(self) -> bool {
        !matches!(self, Token::Name | Token::Extension)
    }
}

/// Why a format cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FormatError {
    /// Nothing, or a name of dots only.
    #[error("the format gives no name")]
    Empty,
    /// A percent sign with something unknown after it.
    #[error("unknown token \"{0}\": expected one of {names}, or %% for a percent sign", names = token_names())]
    UnknownToken(String),
    /// Minutes without hours, or seconds without minutes.
    #[error("{} needs {} (the month is %MM)", .0.name(), .1.name())]
    Incomplete(Token, Token),
    /// A directory format that leaves the destination.
    #[error("the format must be a relative path without \"..\"")]
    Outside,
    /// A file name with a slash.
    #[error("a file name cannot contain \"/\": use --format-dir for directories")]
    Slash,
}

fn token_names() -> String {
    Token::ALL.map(Token::name).join(", ")
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    Text(String),
    Token(Token),
}

/// Text and tokens that describe a directory or a file name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Format {
    pieces: Vec<Piece>,
}

impl Format {
    /// Reads a format for directories, such as `%YYYY/%YYYY-%MM`.
    ///
    /// # Errors
    ///
    /// Fails for an unknown or misleading token and for a path that is empty,
    /// absolute or contains `..`.
    pub fn parse_dir(text: &str) -> Result<Self, FormatError> {
        let format = Self::parse(text)?;
        let mut components = Path::new(text).components();
        if !components.all(|part| matches!(part, Component::Normal(_) | Component::CurDir)) {
            return Err(FormatError::Outside);
        }
        Ok(format)
    }

    /// Reads a format for file names, such as `%YYYY-%MM-%DD_%name`.
    ///
    /// # Errors
    ///
    /// Fails for an unknown or misleading token, a slash, and a format that
    /// gives no name.
    pub fn parse_name(text: &str) -> Result<Self, FormatError> {
        let format = Self::parse(text)?;
        if text.contains('/') {
            return Err(FormatError::Slash);
        }
        let has_name = format.pieces.iter().any(|piece| match piece {
            Piece::Text(text) => text.chars().any(|c| c != '.'),
            Piece::Token(token) => *token != Token::Extension,
        });
        if has_name {
            Ok(format)
        } else {
            Err(FormatError::Empty)
        }
    }

    fn parse(text: &str) -> Result<Self, FormatError> {
        if text.is_empty() {
            return Err(FormatError::Empty);
        }
        let mut pieces = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find('%') {
            let (before, after) = rest.split_at(start);
            push_text(&mut pieces, before);
            if let Some(tail) = after.strip_prefix("%%") {
                push_text(&mut pieces, "%");
                rest = tail;
                continue;
            }
            let (token, tail) = take_token(after)?;
            pieces.push(Piece::Token(token));
            rest = tail;
        }
        push_text(&mut pieces, rest);
        let format = Self { pieces };
        for (token, needed) in [(Token::Minute, Token::Hour), (Token::Second, Token::Minute)] {
            if format.contains(token) && !format.contains(needed) {
                return Err(FormatError::Incomplete(token, needed));
            }
        }
        Ok(format)
    }

    fn contains(&self, token: Token) -> bool {
        self.pieces.contains(&Piece::Token(token))
    }

    /// Whether the format needs the date of a file.
    #[must_use]
    pub fn has_date(&self) -> bool {
        let is_date = |piece: &Piece| matches!(piece, Piece::Token(token) if token.is_date());
        self.pieces.iter().any(is_date)
    }

    /// The directory for the file `name`, relative to the destination. A
    /// token without a value becomes nothing.
    #[must_use]
    pub fn dir(&self, name: &OsStr, date: Option<NaiveDateTime>) -> PathBuf {
        let text = self.fill(name, date);
        Path::new(&text)
            .components()
            .filter(|part| matches!(part, Component::Normal(_)))
            .collect()
    }

    /// The new name for the file `name`. Its extension is kept, unless the
    /// format says where it goes.
    #[must_use]
    pub fn file_name(&self, name: &OsStr, date: Option<NaiveDateTime>) -> OsString {
        let mut text = self.fill(name, date);
        if let (_, Some(extension)) = split_name(name)
            && !self.contains(Token::Extension)
        {
            text.push(".");
            text.push(extension);
        }
        text
    }

    fn fill(&self, name: &OsStr, date: Option<NaiveDateTime>) -> OsString {
        let (stem, extension) = split_name(name);
        let mut filled = OsString::new();
        for piece in &self.pieces {
            match piece {
                Piece::Text(text) => filled.push(text),
                Piece::Token(Token::Name) => filled.push(stem),
                Piece::Token(Token::Extension) => filled.push(extension.unwrap_or_default()),
                Piece::Token(token) => {
                    if let Some(date) = date {
                        filled.push(date_text(*token, date));
                    }
                }
            }
        }
        filled
    }
}

fn push_text(pieces: &mut Vec<Piece>, text: &str) {
    if let Some(Piece::Text(last)) = pieces.last_mut() {
        last.push_str(text);
    } else if !text.is_empty() {
        pieces.push(Piece::Text(text.to_string()));
    }
}

fn take_token(text: &str) -> Result<(Token, &str), FormatError> {
    let after = text.get(1..).unwrap_or_default();
    let first = after.chars().next();
    let run = after.chars().take_while(|c| Some(*c) == first).count();
    let run_end = after
        .char_indices()
        .nth(run)
        .map_or(after.len(), |(i, _)| i);
    let letters = text.get(..=run_end).unwrap_or(text);
    Token::ALL
        .into_iter()
        .find(|token| match token {
            Token::Name | Token::Extension => text.starts_with(token.name()),
            _ => letters == token.name(),
        })
        .map(|token| (token, text.get(token.name().len()..).unwrap_or_default()))
        .ok_or_else(|| FormatError::UnknownToken(letters.to_string()))
}

fn date_text(token: Token, date: NaiveDateTime) -> String {
    match token {
        Token::Year => format!("{:04}", date.year()),
        Token::ShortYear => format!("{:02}", date.year().rem_euclid(100)),
        Token::Month => format!("{:02}", date.month()),
        Token::Day => format!("{:02}", date.day()),
        Token::Hour => format!("{:02}", date.hour()),
        Token::Minute => format!("{:02}", date.minute()),
        Token::Second => format!("{:02}", date.second()),
        Token::Name | Token::Extension => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn date() -> Option<NaiveDateTime> {
        NaiveDate::from_ymd_opt(2024, 3, 5)?.and_hms_opt(14, 7, 9)
    }

    fn dir(format: &str, name: &str) -> String {
        let format = Format::parse_dir(format).unwrap();
        let dir = format.dir(OsStr::new(name), date());
        dir.to_str().unwrap().to_string()
    }

    fn file_name(format: &str, name: &str) -> String {
        let format = Format::parse_name(format).unwrap();
        let name = format.file_name(OsStr::new(name), date());
        name.to_str().unwrap().to_string()
    }

    #[test]
    fn a_directory_is_built_from_the_date() {
        assert_eq!(dir("%YYYY/%YYYY-%MM", "a.jpg"), "2024/2024-03");
        assert_eq!(dir("%YY%MM%DD", "a.jpg"), "240305");
        assert_eq!(dir("Photos of %YYYY/", "a.jpg"), "Photos of 2024");
        assert_eq!(dir("./100%%/%ext", "a.JPG"), "100%/JPG");
    }

    #[test]
    fn a_file_keeps_its_extension() {
        assert_eq!(
            file_name("%YYYY-%MM-%DD_%HH.%mm.%ss", "a.JPG"),
            "2024-03-05_14.07.09.JPG"
        );
        assert_eq!(file_name("%YYYY_%name", "a.tar.gz"), "2024_a.tar.gz");
        assert_eq!(file_name("%YYYY_%name", "README"), "2024_README");
        assert_eq!(file_name("%name_old.%ext", "a.jpg"), "a_old.jpg");
    }

    #[test]
    fn a_format_never_leaves_the_destination() {
        for format in ["/%YYYY", "../%YYYY", "%YYYY/../.."] {
            assert_eq!(Format::parse_dir(format), Err(FormatError::Outside));
        }
        assert_eq!(dir(".%ext./a", "README"), "a");
        assert_eq!(dir("%name", "...rc"), "...rc");
        assert_eq!(Format::parse_name("a/%name"), Err(FormatError::Slash));
        for format in ["", "%ext", ".", "..%ext"] {
            assert_eq!(Format::parse_name(format), Err(FormatError::Empty));
        }
    }

    #[test]
    fn unknown_tokens_are_refused() {
        for (format, token) in [
            ("%yyyy", "%yyyy"),
            ("%YYY-%MM", "%YYY"),
            ("%MMM", "%MMM"),
            ("%Y", "%Y"),
            ("50%", "%"),
            ("%é", "%é"),
        ] {
            assert_eq!(
                Format::parse_dir(format),
                Err(FormatError::UnknownToken(token.to_string())),
                "{format}"
            );
        }
        let message = FormatError::UnknownToken("%d".into()).to_string();
        assert!(message.contains("%YYYY, %YY, %MM"), "{message}");
    }

    #[test]
    fn minutes_are_not_taken_for_the_month() {
        let error = Format::parse_dir("%YYYY-%mm").unwrap_err();
        assert_eq!(error.to_string(), "%mm needs %HH (the month is %MM)");
        assert!(Format::parse_name("%HH-%ss").is_err());
    }

    #[test]
    fn only_date_tokens_need_a_date() {
        assert!(Format::parse_dir("%DD").unwrap().has_date());
        assert!(!Format::parse_dir("%ext/%name").unwrap().has_date());
    }
}
