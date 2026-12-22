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
fn continues_date(previous: char) -> bool {
    is_date_letter(previous)
        || matches!(
            previous.to_ascii_lowercase(),
            'a' | 'b' | 'e' | 'g' | ':' | ']'
        )
}

/// True of codes TEXT refuses, such as `0 kg` without quotes.
pub(in crate::eval) fn is_malformed(code: &str) -> bool {
    let mut number = 1;
    let mut parts = SectionParts::default();
    let mut rest = code;
    let mut previous = None;
    while let Some(ch) = rest.chars().next() {
        let at = rest;
        rest = &rest[ch.len_utf8()..];
        let mut skip_char = || match rest.chars().next() {
            Some(skipped) => {
                rest = &rest[skipped.len_utf8()..];
                true
            }
            None => false,
        };

        let starts_with = |word: &str| {
            at.get(..word.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(word))
        };

        match ch {
            '"' => rest = rest.split_once('"').map_or("", |(_, after)| after),
            '\\' => _ = skip_char(),
            '_' | '*' => {
                if !skip_char() {
                    return true;
                }
            }
            '[' => match rest.split_once(']') {
                Some((inside, after)) if parts.accept_bracket(inside) => {
                    // A color or a condition leaves the section at its start.
                    if is_elapsed_unit(inside) {
                        previous = Some(']');
                    }
                    rest = after;
                    continue;
                }
                _ => return true,
            },
            ';' => {
                number += 1;
                if parts.conflict(number - 1) || parts.text || number > MAX_SECTIONS {
                    return true;
                }

                parts = SectionParts::default();
            }
            '@' => parts.text = true,
            // Not digits of a number: `ss.00`, and `h.0` writes its zero as it is.
            '.' if parts.date && previous.is_some_and(continues_date) => {
                rest = rest.trim_start_matches('0');
            }
            '0' | '#' | '?' => parts.digits = true,
            ':' => parts.colon = true,
            '/' if matches!(previous, None | Some(';')) => return true,
            '.' => parts.point = true,
            _ if starts_with("general") => {
                parts.general = true;
                rest = &at["general".len()..];
            }
            _ if starts_with("am/pm") || starts_with("a/p") => {
                parts.late_meridiem = parts.elapsed;
                parts.date = true;
                rest = &at[if starts_with("a/p") { 3 } else { 5 }..];
            }
            'E' | 'e' if rest.starts_with(['+', '-']) => {
                let has_mantissa = parts.digits || parts.point;
                if !has_mantissa || !rest[1..].starts_with(['0', '#', '?']) {
                    return true;
                }
            }
            'N' | 'n' | 'E' | 'B' => return true,
            'b' | 'e' => parts.date = true,
            _ if is_date_letter(ch) || matches!(ch, 'g' | 'G') => parts.date = true,
            _ if !ch.is_ascii() && (ch.is_lowercase() || ch.is_uppercase()) => parts.date = true,
            _ => {}
        }

        previous = Some(ch);
    }

    parts.conflict(number)
}
