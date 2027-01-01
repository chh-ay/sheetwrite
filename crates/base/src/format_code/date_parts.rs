//! A date or time section of a number format as parts.

use std::ops::Range;

use super::pieces::{Piece, Pieces};
use super::sections;
use super::tokens::{parse_section, Token};

pub const SECONDS_PER_HOUR: u64 = 3_600;
pub const SECONDS_PER_MINUTE: u64 = 60;

/// What a number format makes of a number, for Excel's formula bar and in a CSV file. Of two forms
/// in one code, the later one here wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NumberForm {
    /// Also General and formats of text alone.
    Decimal,
    Percent,
    Time,
    Date,
}

impl NumberForm {
    /// The whole code decides, whichever section shows the number (verified in Excel 16.0.20625).
    #[must_use]
    pub fn of_code(code: &str) -> Self {
        const NUMBER_SECTIONS: usize = 3;

        let (parts, count) = sections(code);
        let shown = parts[..count.min(NUMBER_SECTIONS)].iter();
        shown
            .map(|section| Self::of_section(section))
            .max()
            .unwrap_or(Self::Decimal)
    }

    fn of_section(section: &str) -> Self {
        let Some(read) = parse_section(section) else {
            let lower = section.to_ascii_lowercase();
            let forms = DateParts::of(lower.as_bytes()).filter_map(|part| part.unit.form());
            return forms.max().unwrap_or(Self::Decimal);
        };

        if read.tokens.contains(&Token::Percent) {
            Self::Percent
        } else {
            Self::Decimal
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DateUnit {
    Year {
        digits: usize,
    },
    BuddhistYear {
        digits: usize,
    },
    Era,
    Month,
    Day,
    /// `aaa`, as `ddd`.
    Weekday,
    Hour,
    Minute,
    Second,
    /// `.0` behind any unit.
    SecondFraction,
    /// `[h]`, `[mm]` or `[s]`, by the seconds in one unit.
    Elapsed(u64),
    /// `AM/PM` or `A/P`.
    Meridiem,
    /// The `/` that a locale may write as another sign.
    Separator,
    /// `_` and the character it's as wide as.
    Gap,
    /// The bytes of the section that are shown as they are.
    Text(Range<usize>),
    /// A bracket without an end: the section can't be read.
    Unreadable,
}

impl DateUnit {
    /// `None` for what makes no format a date or a time by itself, as `AM/PM` doesn't.
    const fn form(&self) -> Option<NumberForm> {
        match self {
            Self::Year { .. }
            | Self::BuddhistYear { .. }
            | Self::Era
            | Self::Month
            | Self::Day
            | Self::Weekday => Some(NumberForm::Date),
            Self::Hour | Self::Minute | Self::Second | Self::Elapsed(_) => Some(NumberForm::Time),
            Self::SecondFraction
            | Self::Meridiem
            | Self::Separator
            | Self::Gap
            | Self::Text(_)
            | Self::Unreadable => None,
        }
    }

    /// Whether it makes a section one of a date or time, which `AM/PM` does.
    #[must_use]
    pub fn is_code(&self) -> bool {
        self.form().is_some() || *self == Self::Meridiem
    }

    /// The seconds in a unit of time.
    #[must_use]
    pub const fn seconds(&self) -> Option<u64> {
        match self {
            Self::Hour => Some(SECONDS_PER_HOUR),
            Self::Minute => Some(SECONDS_PER_MINUTE),
            Self::Second => Some(1),
            Self::Elapsed(seconds) => Some(*seconds),
            Self::Year { .. }
            | Self::BuddhistYear { .. }
            | Self::Era
            | Self::Month
            | Self::Day
            | Self::Weekday
            | Self::SecondFraction
            | Self::Meridiem
            | Self::Separator
            | Self::Gap
            | Self::Text(_)
            | Self::Unreadable => None,
        }
    }
}

#[derive(Debug)]
pub struct DatePart {
    pub unit: DateUnit,
    /// Its letters in the section, or the letters inside its brackets.
    pub letters: Range<usize>,
}

/// What the next `m` or `mm` means.
#[derive(Clone, Copy, Debug, PartialEq)]
enum NextM {
    Month,
    Minutes,
    /// The minutes are written, and only another hour or a second right behind brings them back.
    MonthAgain,
    /// `[m]` has counted the minutes, and only another hour brings them back.
    MonthOnly,
}

/// Reads a section in lowercase. `m` and `mm` are minutes after an hour or a second, also with a day
/// between them, and right before a second. After a second they are the month again when the minutes
/// came before it, as in `mm:ss mm`.
#[derive(Debug)]
pub struct DateParts<'a> {
    code: &'a [u8],
    at: usize,
    next_m: NextM,
}

impl<'a> DateParts<'a> {
    #[must_use]
    pub const fn of(code: &'a [u8]) -> Self {
        Self {
            code,
            at: 0,
            next_m: NextM::Month,
        }
    }

    /// The unit that starts at `start`, and the end of what it takes.
    fn unit(&self, start: usize) -> (DateUnit, usize) {
        let first = self.code[start];
        // Only of these does a run of equal ones count. Of all others, one step takes a single one, and
        // counting the run at each step would take the square of its length.
        let is_run = first.is_ascii_alphabetic() || matches!(first, b':' | b',');
        let run = if is_run { run_len(self.code, start) } else { 1 };
        let end = start + run;
        let digits = if run <= 2 { 2 } else { 4 };

        let unit = match first {
            b'y' => DateUnit::Year { digits },
            b'e' => DateUnit::Year { digits: 4 },
            b'b' => DateUnit::BuddhistYear { digits },
            b'g' => DateUnit::Era,
            b'm' if run <= 2
                && (self.next_m == NextM::Minutes
                    || self.next_m != NextM::MonthOnly && second_follows(&self.code[end..])) =>
            {
                DateUnit::Minute
            }
            b'm' => DateUnit::Month,
            b'd' => DateUnit::Day,
            b'h' => DateUnit::Hour,
            b's' => DateUnit::Second,
            b'a' if run >= 3 => DateUnit::Weekday,
            b'.' if is_second_fraction(self.code, start) => {
                return (
                    DateUnit::SecondFraction,
                    end + run_len(self.code, start + 1),
                );
            }
            b'a' if meridiem_len(&self.code[start..]) > 0 => {
                return (
                    DateUnit::Meridiem,
                    start + meridiem_len(&self.code[start..]),
                );
            }
            b'/' => return (DateUnit::Separator, start + 1),
            // Several in a row show one.
            b':' | b',' => DateUnit::Text(start..start + 1),
            _ => return self.text(start),
        };

        (unit, end)
    }

    /// A piece that starts no unit by a letter: quoted text, an escaped character, a gap, a fill, a
    /// bracket, or a run of bytes that mean nothing.
    fn text(&self, start: usize) -> (DateUnit, usize) {
        const CODE_BYTES: &[u8] = b"eymdhsabg.,:[\"\\_*/";

        let mut pieces = Pieces::of(self.code);
        pieces.skip_to(start);
        let unit = match pieces.next() {
            Some((_, Piece::Text(text))) => DateUnit::Text(text),
            Some((_, Piece::Gap(_))) => DateUnit::Gap,
            Some((_, Piece::Fill(_))) => DateUnit::Text(start..start),
            // A color, a condition or a language shows nothing.
            Some((_, Piece::Bracket(inside))) => {
                elapsed_unit(&self.code[inside]).map_or(DateUnit::Text(0..0), DateUnit::Elapsed)
            }
            Some((_, Piece::OpenBracket)) => return (DateUnit::Unreadable, self.code.len()),
            Some((_, Piece::SectionEnd | Piece::Character(_))) | None => {
                let end = self.code[start + 1..]
                    .iter()
                    .position(|next| CODE_BYTES.contains(next))
                    .map_or(self.code.len(), |offset| start + 1 + offset);
                return (DateUnit::Text(start..end), end);
            }
        };
        (unit, pieces.at())
    }
}

impl Iterator for DateParts<'_> {
    type Item = DatePart;

    fn next(&mut self) -> Option<DatePart> {
        let start = self.at;
        if start >= self.code.len() {
            return None;
        }

        let (unit, end) = self.unit(start);
        self.at = end;
        self.next_m = match (unit.seconds(), self.next_m) {
            (Some(SECONDS_PER_HOUR), _) | (Some(1), NextM::Month) => NextM::Minutes,
            (Some(SECONDS_PER_MINUTE), _) if unit == DateUnit::Minute => NextM::MonthAgain,
            (Some(SECONDS_PER_MINUTE), _) => NextM::MonthOnly,
            (_, NextM::Minutes) if unit == DateUnit::Month => NextM::MonthAgain,
            (_, next_m) => next_m,
        };
        let letters = if matches!(unit, DateUnit::Elapsed(_)) {
            start + 1..end - 1
        } else {
            start..end
        };
        Some(DatePart { unit, letters })
    }
}

/// Whether the point at `at` starts the fraction of a second, which it does behind any unit:
/// `hh.00` shows it too.
#[must_use]
pub fn is_second_fraction(code: &[u8], at: usize) -> bool {
    code[at] == b'.' && code.get(at + 1) == Some(&b'0')
}

/// A second, or its fraction alone (`mm:.0`), makes an `m` before it minutes; `[s]` doesn't.
fn second_follows(rest: &[u8]) -> bool {
    let next = Pieces::of(rest).find_map(|(at, piece)| match piece {
        Piece::Character(byte) if b"seymdhb".contains(&byte) || is_second_fraction(rest, at) => {
            Some(byte)
        }
        Piece::Bracket(_) | Piece::OpenBracket => Some(b'['),
        Piece::Text(_)
        | Piece::Gap(_)
        | Piece::Fill(_)
        | Piece::SectionEnd
        | Piece::Character(_) => None,
    });
    matches!(next, Some(b's' | b'.'))
}

/// The length of the `AM/PM` or `A/P` that `rest` starts with, in any case; 0 without one.
pub fn meridiem_len(rest: &[u8]) -> usize {
    [&b"am/pm"[..], b"a/p"]
        .into_iter()
        .find(|word| {
            rest.get(..word.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(word))
        })
        .map_or(0, <[u8]>::len)
}

/// The seconds in one unit of the elapsed time that a bracket such as `[h]`, `[MM]` or `[ss]` holds;
/// `None` for any other bracket.
pub(super) fn elapsed_unit(inside: &[u8]) -> Option<u64> {
    let first = inside.first()?.to_ascii_lowercase();
    let seconds = match first {
        b'h' => SECONDS_PER_HOUR,
        b'm' => SECONDS_PER_MINUTE,
        b's' => 1,
        _ => return None,
    };
    inside
        .iter()
        .all(|byte| byte.eq_ignore_ascii_case(&first))
        .then_some(seconds)
}

#[must_use]
pub fn run_len(code: &[u8], index: usize) -> usize {
    code[index..]
        .iter()
        .take_while(|&&next| next == code[index])
        .count()
}
