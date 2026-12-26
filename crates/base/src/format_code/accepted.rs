//! Which number format codes TEXT takes.

use super::date_parts::{elapsed_unit, meridiem_len};
use super::pieces::{Piece, Pieces};
use super::tokens::{starts_with_general, GENERAL};
use super::{is_date_letter, MAX_SECTIONS};

const COLORS: [&str; 8] = [
    "black", "blue", "cyan", "green", "magenta", "red", "white", "yellow",
];
const COLOR_COUNT: u8 = 56;

fn is_known_bracket(inside: &str) -> bool {
    let lower = inside.to_ascii_lowercase();
    inside.starts_with(['$', '<', '>', '=', '~'])
        || lower.starts_with("dbnum")
        || lower.starts_with("natnum")
        || COLORS.contains(&lower.as_str())
        || lower.strip_prefix("color").is_some_and(|index| {
            index
                .trim()
                .parse()
                .is_ok_and(|color: u8| (1..=COLOR_COUNT).contains(&color))
        })
}

/// What a character means to a fraction.
#[derive(Clone, Copy)]
enum Mark {
    Digit,
    Comma,
    Point,
    Exponent,
    Slash,
    Literal,
}

impl Mark {
    fn of(byte: u8, rest: &str) -> Self {
        match byte {
            b'0'..=b'9' | b'#' | b'?' => Self::Digit,
            b',' => Self::Comma,
            b'.' => Self::Point,
            b'/' => Self::Slash,
            b'E' | b'e' if rest.starts_with(['+', '-']) => Self::Exponent,
            _ => Self::Literal,
        }
    }
}

/// How far the fraction of a number section, such as `# ??/??`, is read.
/// Excel takes one fraction in a section, of whole numbers without commas.
#[derive(Clone, Copy, Default)]
enum Fraction {
    /// No digits a slash could follow.
    #[default]
    Start,
    /// In digits that can be a numerator.
    Numerator,
    /// Past them, in text such as the space of `0 /0`.
    AfterNumerator,
    /// In digits with a comma, which are no numerator.
    Grouped,
    /// Past a decimal point or an exponent, where no fraction can follow.
    Decimal,
    Slash,
    Denominator,
    /// At a comma that ends the denominator.
    DenominatorComma,
    Complete,
    Refused,
}

impl Fraction {
    const fn step(self, mark: Mark) -> Self {
        match (self, mark) {
            (Self::Refused, _)
            | (Self::Start | Self::Grouped | Self::Decimal, Mark::Slash)
            | (Self::Slash, Mark::Comma | Mark::Point | Mark::Exponent | Mark::Slash)
            | (Self::Denominator, Mark::Point | Mark::Exponent | Mark::Slash)
            | (Self::DenominatorComma, Mark::Digit | Mark::Point | Mark::Exponent | Mark::Slash)
            | (Self::Complete, Mark::Exponent | Mark::Slash) => Self::Refused,

            (Self::Start | Self::Numerator | Self::AfterNumerator, Mark::Digit) => Self::Numerator,
            (Self::Numerator | Self::AfterNumerator, Mark::Literal) => Self::AfterNumerator,
            (Self::Numerator | Self::AfterNumerator, Mark::Slash)
            | (Self::Slash, Mark::Literal) => Self::Slash,
            (Self::Start | Self::Numerator | Self::AfterNumerator, Mark::Comma)
            | (Self::Grouped, Mark::Digit | Mark::Comma) => Self::Grouped,
            (Self::Start | Self::Grouped, Mark::Literal) => Self::Start,
            (
                Self::Start | Self::Numerator | Self::AfterNumerator | Self::Grouped,
                Mark::Point | Mark::Exponent,
            )
            | (Self::Decimal, _) => Self::Decimal,

            (Self::Slash | Self::Denominator, Mark::Digit) => Self::Denominator,
            (Self::Denominator | Self::DenominatorComma, Mark::Comma) => Self::DenominatorComma,
            (Self::Denominator | Self::DenominatorComma, Mark::Literal) | (Self::Complete, _) => {
                Self::Complete
            }
        }
    }
}

#[derive(Default)]
struct SectionParts {
    digits: bool,
    point: bool,
    general: bool,
    text: bool,
    date: bool,
    elapsed: bool,
    hour: bool,
    exponent: bool,
    fraction: Fraction,
    /// AM/PM after an elapsed unit; before one, Excel takes it.
    late_meridiem: bool,
    colon: bool,
}

impl SectionParts {
    /// Refuses an unknown bracket, a second elapsed unit and one after an
    /// hour, and a condition from the third section on.
    fn accept_bracket(&mut self, inside: &str, number: usize) -> bool {
        const LAST_WITH_CONDITION: usize = 2;
        if elapsed_unit(inside.as_bytes()).is_none() {
            let is_condition = inside.starts_with(['<', '>', '=']);
            return is_known_bracket(inside) && (number <= LAST_WITH_CONDITION || !is_condition);
        }

        let is_first = !self.elapsed && !self.hour;
        self.elapsed = true;
        self.date = true;
        is_first
    }

    /// Refuses a second exponent, and one without digits on both sides.
    /// `rest` starts with the exponent's sign.
    fn accept_exponent(&mut self, rest: &str) -> bool {
        let is_first = !std::mem::replace(&mut self.exponent, true);
        let has_digit = rest[1..].starts_with(['0', '#', '?']);
        is_first && has_digit && (self.digits || self.point)
    }

    /// Refuses a comma between two places of an exponent, as `0E+0,0`, but
    /// not after a point, as `0.0E+0,0`, nor at the end, as `0E+0,`.
    fn refuses_comma(&self, previous: Option<u8>, rest: &str) -> bool {
        let next = rest.bytes().next();
        self.exponent && !self.point && previous.is_some_and(is_place) && next.is_some_and(is_place)
    }

    /// Whether the character at `start` can stand there. `pieces` is behind it, and goes on behind the
    /// word that it starts.
    fn accept_character(
        &mut self,
        code: &str,
        start: usize,
        pieces: &mut Pieces<'_>,
        previous: Option<u8>,
    ) -> bool {
        let here = &code[start..];
        let rest = &code[pieces.at()..];

        match code.as_bytes()[start] {
            b'@' => self.text = true,
            // Not digits of a number: `ss.00`, and `h.0` writes its zero as it is.
            b'.' if self.date && previous.is_some_and(continues_date) => {
                let zeros = rest.bytes().take_while(|&byte| byte == b'0').count();
                pieces.skip_to(pieces.at() + zeros);
            }
            b',' if self.refuses_comma(previous, rest) => return false,
            b'0' | b'#' | b'?' => self.digits = true,
            b':' => self.colon = true,
            b'/' if self.has_no_code() => return false,
            b'.' => self.point = true,
            b'G' | b'g' if starts_with_general(here) => {
                self.general = true;
                pieces.skip_to(start + GENERAL.len());
            }
            b'A' | b'a' if meridiem_len(here.as_bytes()) > 0 => {
                self.late_meridiem = self.elapsed;
                self.date = true;
                pieces.skip_to(start + meridiem_len(here.as_bytes()));
            }
            b'E' | b'e' if !self.date && rest.starts_with(['+', '-']) => {
                return self.accept_exponent(rest);
            }
            b'N' | b'n' | b'E' | b'B' => return false,
            byte => {
                self.date |= is_date_letter(byte) || here.starts_with(is_foreign_letter);
                self.hour |= matches!(byte, b'h' | b'H');
            }
        }

        true
    }

    const fn conflict(&self, number: usize) -> bool {
        (self.digits && (self.text || self.date || self.colon))
            || (number == MAX_SECTIONS && (self.digits || self.date))
            || (self.general && self.text)
            || self.late_meridiem
            || (!self.date && matches!(self.fraction, Fraction::Slash | Fraction::Refused))
    }

    /// Whether nothing before says what a slash divides.
    const fn has_no_code(&self) -> bool {
        matches!(self.fraction, Fraction::Start) && !self.date && !self.colon
    }
}

/// Whether a decimal point after `previous` still belongs to a date or time.
const fn continues_date(previous: u8) -> bool {
    is_date_letter(previous) || matches!(previous, b'a' | b'A' | b':' | b']')
}

const fn is_place(byte: u8) -> bool {
    matches!(byte, b'0' | b'#' | b'?')
}

const fn is_foreign_letter(ch: char) -> bool {
    !ch.is_ascii() && (ch.is_lowercase() || ch.is_uppercase())
}

/// True of codes TEXT refuses, such as `0 kg` without quotes.
#[must_use]
pub fn is_malformed(code: &str) -> bool {
    let mut number = 1;
    let mut parts = SectionParts::default();
    let mut previous = None;
    let mut pieces = Pieces::of(code.as_bytes());
    while let Some((start, piece)) = pieces.next() {
        let byte = code.as_bytes()[start];
        match piece {
            Piece::Text(taken) | Piece::Gap(taken) | Piece::Fill(taken) => {
                let has_ended = taken.is_empty() && byte != b'"';
                if has_ended {
                    return true;
                }
            }
            Piece::OpenBracket => return true,
            Piece::Bracket(inside) => {
                if !parts.accept_bracket(&code[inside], number) {
                    return true;
                }

                // A color or a condition leaves the section at its start.
                if parts.elapsed {
                    previous = Some(b']');
                }
                continue;
            }
            Piece::SectionEnd => {
                if parts.conflict(number) || parts.text || number == MAX_SECTIONS {
                    return true;
                }

                number += 1;
                parts = SectionParts::default();
            }
            Piece::Character(_) => {
                if !parts.accept_character(code, start, &mut pieces, previous) {
                    return true;
                }
            }
        }

        parts.fraction = parts.fraction.step(Mark::of(byte, &code[pieces.at()..]));
        previous = Some(byte);
    }
    parts.conflict(number)
}
