//! Which number format codes TEXT takes.

use super::super::date::is_elapsed_unit;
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
    fn of(ch: char, rest: &str) -> Self {
        match ch {
            '0'..='9' | '#' | '?' => Self::Digit,
            ',' => Self::Comma,
            '.' => Self::Point,
            '/' => Self::Slash,
            'E' | 'e' if rest.starts_with(['+', '-']) => Self::Exponent,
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
        if !is_elapsed_unit(inside) {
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
const fn continues_date(previous: char) -> bool {
    is_date_letter(previous)
        || matches!(
            previous.to_ascii_lowercase(),
            'a' | 'b' | 'e' | 'g' | ':' | ']'
        )
}

const fn is_place(ch: char) -> bool {
    matches!(ch, '0' | '#' | '?')
}

const fn is_date_code(ch: char) -> bool {
    is_date_letter(ch)
        || matches!(ch, 'b' | 'e' | 'G' | 'g')
        || (!ch.is_ascii() && (ch.is_lowercase() || ch.is_uppercase()))
}

/// True of codes TEXT refuses, such as `0 kg` without quotes.
pub(in crate::eval) fn is_malformed(code: &str) -> bool {
    let mut number = 1;
    let mut parts = SectionParts::default();
    let mut chars = code.chars();
    let mut previous = None;
    loop {
        let at = chars.as_str();
        let Some(ch) = chars.next() else {
            return parts.conflict(number);
        };
        let starts_with = |word: &str| {
            at.get(..word.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(word))
        };

        match ch {
            '"' => _ = chars.any(|next| next == '"'),
            '\\' => _ = chars.next(),
            '_' | '*' => {
                if chars.next().is_none() {
                    return true;
                }
            }
            '[' => {
                let bracket = chars.as_str();
                let Some(end) = bracket.find(']') else {
                    return true;
                };
                if !parts.accept_bracket(&bracket[..end], number) {
                    return true;
                }

                // A color or a condition leaves the section at its start.
                if parts.elapsed {
                    previous = Some(']');
                }
                chars = bracket[end + 1..].chars();
                continue;
            }
            ';' => {
                if parts.conflict(number) || parts.text || number == MAX_SECTIONS {
                    return true;
                }

                number += 1;
                parts = SectionParts::default();
            }
            '@' => parts.text = true,
            // Not digits of a number: `ss.00`, and `h.0` writes its zero as it is.
            '.' if parts.date && previous.is_some_and(continues_date) => {
                while chars.as_str().starts_with('0') {
                    chars.next();
                }
            }
            // `0E+0,0` is refused, `0.0E+0,0` and `0E+0,` are not.
            ',' if parts.exponent
                && !parts.point
                && previous.is_some_and(is_place)
                && chars.as_str().starts_with(is_place) =>
            {
                return true;
            }
            '0' | '#' | '?' => parts.digits = true,
            ':' => parts.colon = true,
            '/' if parts.has_no_code() => return true,
            '.' => parts.point = true,
            'G' | 'g' if starts_with("general") => {
                parts.general = true;
                chars = at["general".len()..].chars();
            }
            'A' | 'a' if starts_with("am/pm") || starts_with("a/p") => {
                parts.late_meridiem = parts.elapsed;
                parts.date = true;
                chars = at[if starts_with("a/p") { 3 } else { 5 }..].chars();
            }
            'E' | 'e' if !parts.date && chars.as_str().starts_with(['+', '-']) => {
                if !parts.accept_exponent(chars.as_str()) {
                    return true;
                }
            }
            'N' | 'n' | 'E' | 'B' => return true,
            _ => {
                parts.date |= is_date_code(ch);
                parts.hour |= matches!(ch, 'h' | 'H');
            }
        }

        parts.fraction = parts.fraction.step(Mark::of(ch, chars.as_str()));
        previous = Some(ch);
    }
}
