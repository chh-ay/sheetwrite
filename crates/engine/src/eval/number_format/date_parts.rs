//! A date or time section of a number format as parts.

use std::ops::Range;

use super::tokens::parse_section;
use super::{code_bytes, sections};

pub(in crate::eval) const SECONDS_PER_HOUR: u64 = 3_600;
pub(in crate::eval) const SECONDS_PER_MINUTE: u64 = 60;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum DateKind {
    Date,
    Time,
}

/// What a cell with this format shows: a date, a time, or `None` for a number or a text. A date in
/// one of the sections for numbers makes it a date, and otherwise a time there makes it a time.
pub(crate) fn date_kind(code: &str) -> Option<DateKind> {
    const NUMBER_SECTIONS: usize = 3;

    let (parts, count) = sections(code);
    let mut kind = None;
    for section in &parts[..count.min(NUMBER_SECTIONS)] {
        if parse_section(section).is_some() {
            continue;
        }

        let lower = section.to_ascii_lowercase();
        for part in DateParts::of(lower.as_bytes()) {
            match part.unit.kind() {
                Some(DateKind::Date) => return Some(DateKind::Date),
                Some(DateKind::Time) => kind = Some(DateKind::Time),
                None => {}
            }
        }
    }
    kind
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::eval) enum DateUnit {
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
    /// `None` for what makes no section a date or a time by itself.
    pub(in crate::eval) const fn kind(&self) -> Option<DateKind> {
        match self {
            Self::Year { .. }
            | Self::BuddhistYear { .. }
            | Self::Era
            | Self::Month
            | Self::Day
            | Self::Weekday => Some(DateKind::Date),
            Self::Hour | Self::Minute | Self::Second | Self::Elapsed(_) | Self::Meridiem => {
                Some(DateKind::Time)
            }
            Self::SecondFraction
            | Self::Separator
            | Self::Gap
            | Self::Text(_)
            | Self::Unreadable => None,
        }
    }

    /// The seconds in a unit of time.
    pub(in crate::eval) const fn seconds(&self) -> Option<u64> {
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

pub(in crate::eval) struct DatePart {
    pub(in crate::eval) unit: DateUnit,
    /// Its letters in the section, or the letters inside its brackets.
    pub(in crate::eval) letters: Range<usize>,
}

/// What the next `m` or `mm` means.
#[derive(Clone, Copy, PartialEq)]
enum NextM {
    Month,
    Minutes,
    /// The minutes are written, and only another hour brings them back.
    MonthAgain,
}

/// Reads a section in lowercase. `m` and `mm` are minutes after an hour or a second, also with a day
/// between them, and right before a second. After a second they are the month again when the minutes
/// came before it, as in `mm:ss mm`.
pub(in crate::eval) struct DateParts<'a> {
    code: &'a [u8],
    at: usize,
    next_m: NextM,
}

impl<'a> DateParts<'a> {
    pub(in crate::eval) const fn of(code: &'a [u8]) -> Self {
        Self {
            code,
            at: 0,
            next_m: NextM::Month,
        }
    }

    /// The unit that starts at `start` with `run` equal letters, and the end of what it takes.
    fn unit(&self, start: usize, run: usize) -> (DateUnit, usize) {
        let end = start + run;
        let digits = if run <= 2 { 2 } else { 4 };

        let unit = match self.code[start] {
            b'y' => DateUnit::Year { digits },
            b'e' => DateUnit::Year { digits: 4 },
            b'b' => DateUnit::BuddhistYear { digits },
            b'g' => DateUnit::Era,
            b'm' if run <= 2
                && (self.next_m == NextM::Minutes || second_follows(&self.code[end..])) =>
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
            b'[' => return self.bracket(start),
            _ => return self.text(start, run),
        };

        (unit, end)
    }

    fn bracket(&self, start: usize) -> (DateUnit, usize) {
        let rest = &self.code[start + 1..];
        let Some(length) = rest.iter().position(|&byte| byte == b']') else {
            return (DateUnit::Unreadable, self.code.len());
        };

        // A color, a condition or a language shows nothing.
        let unit = elapsed_unit(&rest[..length]).map_or(DateUnit::Text(0..0), DateUnit::Elapsed);
        (unit, start + length + 2)
    }

    /// Quoted text, an escaped character, a gap, a fill, or a run of bytes that start no code. Every
    /// cut falls between characters.
    fn text(&self, start: usize, run: usize) -> (DateUnit, usize) {
        const CODE_BYTES: &[u8] = b"eymdhsabg.,:[\"\\_*/";

        let code = self.code;
        // A character's bytes behind the first one start with the bits `10`.
        let next_character_end = || {
            let rest = code.get(start + 2..).unwrap_or_default();
            let continuation = rest.iter().take_while(|&&byte| (byte & 0xC0) == 0x80);
            (start + 2 + continuation.count()).min(code.len())
        };
        let (shown, end) = match code[start] {
            b'a' if meridiem_len(&code[start..]) > 0 => {
                return (DateUnit::Meridiem, start + meridiem_len(&code[start..]));
            }
            b'/' => return (DateUnit::Separator, start + 1),
            b'_' => return (DateUnit::Gap, next_character_end()),
            b'*' => (start..start, next_character_end()),
            b'\\' => {
                let end = next_character_end();
                ((start + 1).min(end)..end, end)
            }
            b'"' => {
                let inside = start + 1;
                let closing = code[inside..].iter().position(|&byte| byte == b'"');
                let end = closing.map_or(code.len(), |length| inside + length);
                (inside..end, (end + 1).min(code.len()))
            }
            // Several in a row show one.
            b':' | b',' => (start..start + 1, start + run),
            _ => {
                let end = code[start + 1..]
                    .iter()
                    .position(|next| CODE_BYTES.contains(next))
                    .map_or(code.len(), |offset| start + 1 + offset);
                (start..end, end)
            }
        };
        (DateUnit::Text(shown), end)
    }
}

impl Iterator for DateParts<'_> {
    type Item = DatePart;

    fn next(&mut self) -> Option<DatePart> {
        let start = self.at;
        if start >= self.code.len() {
            return None;
        }

        let (unit, end) = self.unit(start, run_len(self.code, start));
        self.at = end;
        self.next_m = match (unit.seconds(), self.next_m) {
            (Some(SECONDS_PER_HOUR), _) | (Some(1), NextM::Month) => NextM::Minutes,
            (Some(SECONDS_PER_MINUTE), _) => NextM::MonthAgain,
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
pub(in crate::eval) fn is_second_fraction(code: &[u8], at: usize) -> bool {
    code[at] == b'.' && code.get(at + 1) == Some(&b'0')
}

/// A second, or its fraction alone (`mm:.0`), makes an `m` before it minutes.
fn second_follows(rest: &[u8]) -> bool {
    code_bytes(rest)
        .find(|&(at, byte)| b"seymdhb".contains(&byte) || is_second_fraction(rest, at))
        .is_some_and(|(_, byte)| matches!(byte, b's' | b'.'))
}

/// The length of the `AM/PM` or `A/P` that `rest` starts with, in any case; 0 without one.
pub(in crate::eval) fn meridiem_len(rest: &[u8]) -> usize {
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

pub(in crate::eval) fn run_len(code: &[u8], index: usize) -> usize {
    code[index..]
        .iter()
        .take_while(|&&next| next == code[index])
        .count()
}
