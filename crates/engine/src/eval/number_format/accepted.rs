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

#[derive(Default)]
struct SectionParts {
    digits: bool,
    point: bool,
    general: bool,
    text: bool,
    date: bool,
    elapsed: bool,
    /// AM/PM after an elapsed unit; before one, Excel takes it.
    late_meridiem: bool,
    colon: bool,
}

impl SectionParts {
    /// Refuses an unknown bracket and a second elapsed unit.
    fn accept_bracket(&mut self, inside: &str) -> bool {
        if !is_elapsed_unit(inside) {
            return is_known_bracket(inside);
        }

        let is_first = !self.elapsed;
        self.elapsed = true;
        self.date = true;
        is_first
    }

    const fn conflict(&self, number: usize) -> bool {
        (self.digits && (self.text || self.date || self.colon || number == MAX_SECTIONS))
            || (self.general && self.text)
            || self.late_meridiem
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
                if !parts.accept_bracket(&bracket[..end]) {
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
            '0' | '#' | '?' => parts.digits = true,
            ':' => parts.colon = true,
            '/' if matches!(previous, None | Some(';')) => return true,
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
            'E' | 'e' if chars.as_str().starts_with(['+', '-']) => {
                let has_mantissa = parts.digits || parts.point;
                let digit = chars.clone().nth(1);
                if !has_mantissa || !matches!(digit, Some('0' | '#' | '?')) {
                    return true;
                }
            }
            'N' | 'n' | 'E' | 'B' => return true,
            _ => parts.date |= is_date_code(ch),
        }

        previous = Some(ch);
    }
}
