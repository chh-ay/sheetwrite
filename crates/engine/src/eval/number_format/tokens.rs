//! A section of a number format as tokens.

use super::is_date_letter;
use crate::eval::date::{is_elapsed_unit, meridiem_len};

/// Literal text borrows from the format code.
#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(
        variant_size_differences,
        reason = "24 bytes on 64-bit hosts only; boxing the literal would allocate per token of every format"
    )
)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Token<'a> {
    Literal(&'a str),
    Comma,
    /// `0` always shows a digit, `#` only a significant one, `?` a space for
    /// an insignificant one.
    Digit(char),
    Point,
    Percent,
    /// The line of a fraction, or a literal `/` in a section that has none.
    Slash,
    /// The written denominator of `?/16`.
    Denominator(u32),
    /// `E+` writes the exponent sign always, `E-` only when negative.
    Exponent {
        always_signed: bool,
    },
    General,
}

impl Token<'_> {
    pub(super) const fn is_place(&self) -> bool {
        matches!(self, Self::Digit(_))
    }

    /// The token as text, where it stands for no digits.
    pub(super) const fn literal(&self) -> &str {
        match self {
            Self::Literal(text) => text,
            Self::Comma => ",",
            Self::Point => ".",
            Self::Percent => "%",
            Self::Slash => "/",
            Self::Digit(_) | Self::Denominator(_) | Self::Exponent { .. } | Self::General => "",
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Section<'a> {
    pub(super) tokens: Vec<Token<'a>>,
    pub(super) grouped: bool,
    pub(super) thousands_scale: i32,
    /// A comma right behind a denominator, which Excel accepts and then can't show.
    pub(super) refused: bool,
}

fn char_at(code: &str, index: usize, ch: char) -> &str {
    &code[index..index + ch.len_utf8()]
}

/// `None` when the section is one of a date or time, or can't be read.
pub(super) fn parse_section(code: &str) -> Option<Section<'_>> {
    const GENERAL_REST: &str = "eneral";
    let mut section = Section {
        tokens: Vec::with_capacity(code.len()),
        ..Section::default()
    };
    let mut chars = code.char_indices().peekable();
    while let Some((index, ch)) = chars.next() {
        let token = match ch {
            '0' | '#' | '?' => Token::Digit(ch),
            '.' => Token::Point,
            '%' => Token::Percent,
            ',' => Token::Comma,
            '/' => {
                section.tokens.push(Token::Slash);
                let rest = &code[index + 1..];
                let written = rest
                    .find(|next: char| !next.is_ascii_digit())
                    .map_or(rest, |end| &rest[..end]);
                let follows_places = section.tokens.iter().any(Token::is_place);
                if !follows_places || written.starts_with('0') {
                    continue;
                }
                let Ok(denominator) = written.parse() else {
                    continue;
                };
                chars.nth(written.len() - 1);
                Token::Denominator(denominator)
            }
            '"' => {
                let start = index + 1;
                let end = chars
                    .by_ref()
                    .find(|&(_, next)| next == '"')
                    .map_or(code.len(), |(end, _)| end);
                Token::Literal(&code[start..end])
            }
            '\\' => {
                let (next_index, next) = chars.next()?;
                Token::Literal(char_at(code, next_index, next))
            }
            '_' => {
                chars.next();
                Token::Literal(" ")
            }
            '*' => {
                chars.next();
                continue;
            }
            // Colors and conditions change no characters; a currency tag writes its symbol.
            '[' => {
                let end = chars
                    .by_ref()
                    .find(|&(_, next)| next == ']')
                    .map_or(code.len(), |(end, _)| end);
                let inside = &code[index + 1..end];
                if is_elapsed_unit(inside) {
                    return None;
                }

                let symbol = bracket_symbol(inside);
                if symbol.is_empty() {
                    continue;
                }
                Token::Literal(symbol)
            }
            'E' | 'e' if matches!(chars.peek(), Some((_, '+' | '-'))) => Token::Exponent {
                always_signed: chars.next().map(|(_, sign)| sign) == Some('+'),
            },
            'G' | 'g' => {
                let rest = code.get(index + 1..index + 1 + GENERAL_REST.len())?;
                if !rest.eq_ignore_ascii_case(GENERAL_REST) {
                    return None;
                }
                chars.nth(GENERAL_REST.len() - 1);
                Token::General
            }
            'A' | 'a' if starts_date_word(&code.as_bytes()[index..]) => return None,
            _ if is_date_letter(ch) || ch == 'b' => return None,
            _ => Token::Literal(char_at(code, index, ch)),
        };
        section.tokens.push(token);
    }
    settle_commas(&mut section);
    Some(section)
}

/// `A/P`, `AM/PM`, and `aaa`, the name of the day.
fn starts_date_word(code: &[u8]) -> bool {
    let mut start = [0; 5];
    let length = code.len().min(start.len());
    start[..length].copy_from_slice(&code[..length]);
    start.make_ascii_lowercase();
    start.starts_with(b"aaa") || meridiem_len(&start) > 0
}

/// Returns `€` for `[$€-407]` and `CHF` for `[$CHF]`; empty for a locale tag alone (`[$-407]`) and
/// for any other bracket.
fn bracket_symbol(content: &str) -> &str {
    let Some(tag) = content.strip_prefix('$') else {
        return "";
    };
    tag.split_once('-').map_or(tag, |(symbol, _)| symbol)
}

/// What stands before a comma decides what it means.
#[derive(Clone, Copy, PartialEq)]
enum Before {
    /// A comma after text is text.
    Text,
    /// Of several commas in a row, one is shown.
    ShownComma,
    /// A comma after a digit or the point writes nothing.
    Digit,
}

/// Removes the commas that write nothing. Between whole digits one groups thousands, and each one
/// right after the last whole digit, or the last digit of all (`#,##0.0,,`), divides the value by
/// 1,000. One with an exponent or a fraction in its section divides nothing.
fn settle_commas(section: &mut Section<'_>) {
    let tokens = &mut section.tokens;
    if !tokens.iter().any(|token| matches!(token, Token::Comma)) {
        return;
    }

    let whole_end = tokens
        .iter()
        .position(|token| matches!(token, Token::Point | Token::Exponent { .. } | Token::Slash))
        .unwrap_or(tokens.len());
    let last_whole = tokens[..whole_end].iter().rposition(Token::is_place);
    let last = tokens.iter().rposition(Token::is_place);
    let slash = tokens.iter().position(|token| *token == Token::Slash);
    let has_exponent = tokens
        .iter()
        .any(|token| matches!(token, Token::Exponent { .. }));
    let denominator_end = slash.and_then(|at| {
        let start = at + tokens[at..].iter().position(Token::is_place)?;
        let places = tokens[start..].iter().take_while(|token| token.is_place());
        Some(start + places.count())
    });

    let mut before = Before::Text;
    let mut kept = 0;
    for index in 0..tokens.len() {
        let token = tokens[index];
        if token != Token::Comma {
            before = match token {
                Token::Digit(_) | Token::Point | Token::Denominator(_) => Before::Digit,
                Token::Literal(text) if matches!(text.as_bytes(), [b'1'..=b'9']) => Before::Digit,
                _ => Before::Text,
            };
        } else if before == Before::ShownComma {
            continue;
        } else if before == Before::Digit {
            let is_behind_whole = Some(index) > last_whole && index < whole_end;
            if denominator_end == Some(index) {
                section.refused = true;
            } else if is_behind_whole || Some(index) > last {
                if slash.is_none() && !has_exponent {
                    section.thousands_scale += 1;
                }
            } else if index < whole_end {
                let next = tokens[index..].iter().find(|next| **next != Token::Comma);
                section.grouped |= next.is_some_and(Token::is_place);
            }
            continue;
        } else {
            before = Before::ShownComma;
        }
        tokens.swap(kept, index);
        kept += 1;
    }
    tokens.truncate(kept);
}
