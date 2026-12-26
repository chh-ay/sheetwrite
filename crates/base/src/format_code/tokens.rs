//! A section of a number format as tokens.

use std::iter::Peekable;
use std::str::CharIndices;

use super::date_parts::{elapsed_unit, meridiem_len};
use super::is_date_letter;

/// Literal text borrows from the format code.
#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(
        variant_size_differences,
        reason = "24 bytes on 64-bit hosts only; boxing the literal would allocate per token of every format"
    )
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token<'a> {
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
    #[must_use]
    pub const fn is_place(&self) -> bool {
        self.placeholder().is_some()
    }

    #[must_use]
    pub const fn placeholder(&self) -> Option<char> {
        if let Self::Digit(placeholder) = self {
            Some(*placeholder)
        } else {
            None
        }
    }

    #[must_use]
    pub const fn written_denominator(&self) -> Option<u32> {
        if let Self::Denominator(written) = self {
            Some(*written)
        } else {
            None
        }
    }

    /// Whether a comma behind this belongs to it, as behind a digit, and isn't text.
    const fn takes_comma(self) -> bool {
        matches!(self, Self::Digit(_) | Self::Point | Self::Denominator(_))
            || matches!(self, Self::Literal(text) if matches!(text.as_bytes(), [b'1'..=b'9']))
    }

    /// The characters it takes, one for a place.
    #[must_use]
    pub fn shown_width(&self) -> usize {
        if self.is_place() {
            1
        } else {
            self.literal().chars().count()
        }
    }

    /// The token as text, where it stands for no digits.
    #[must_use]
    pub const fn literal(&self) -> &str {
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
pub struct Section<'a> {
    pub tokens: Vec<Token<'a>>,
    pub grouped: bool,
    pub thousands_scale: i32,
    /// A comma right behind a denominator, which Excel accepts and then can't show.
    pub refused: bool,
}

impl Section<'_> {
    /// The number that `rest` starts with, the 16 of `?/16`. A place right behind it is taken by
    /// Excel, which then can't show it.
    fn read_denominator(
        &mut self,
        rest: &str,
        chars: &mut Peekable<CharIndices<'_>>,
    ) -> Option<Token<'static>> {
        let end = rest.find(|next: char| !next.is_ascii_digit());
        let (digits, behind) = rest.split_at(end.unwrap_or(rest.len()));
        self.refused |= behind.starts_with(['0', '#', '?']);
        for _ in 1..digits.len() {
            chars.next();
        }

        digits.parse().ok().map(Token::Denominator)
    }

    fn ends_in_denominator(&self) -> bool {
        let places = self
            .tokens
            .iter()
            .rev()
            .take_while(|token| token.is_place());
        let start = self.tokens.len() - places.count();
        start < self.tokens.len()
            && self.tokens[..start].contains(&Token::Slash)
            && !self.tokens[..start]
                .iter()
                .rev()
                .take_while(|token| **token != Token::Slash)
                .any(|token| token.is_place() || token.written_denominator().is_some())
    }

    fn has_exponent(&self) -> bool {
        self.tokens
            .iter()
            .any(|token| matches!(token, Token::Exponent { .. }))
    }
}

fn char_at(code: &str, index: usize, ch: char) -> &str {
    &code[index..index + ch.len_utf8()]
}

/// `None` when the section is one of a date or time, or can't be read.
pub fn parse_section(code: &str) -> Option<Section<'_>> {
    let mut section = Section::default();
    let mut chars = code.char_indices().peekable();
    // From the slash of a fraction up to its denominator, with any text between.
    let mut awaits_denominator = false;
    while let Some((index, ch)) = chars.next() {
        let token = match ch {
            '0' | '#' | '?' => {
                awaits_denominator = false;
                Token::Digit(ch)
            }
            '1'..='9' if awaits_denominator => {
                awaits_denominator = false;
                section.read_denominator(&code[index..], &mut chars)?
            }
            '.' => Token::Point,
            '%' => Token::Percent,
            ',' => Token::Comma,
            // Excel takes a digit behind the places of a denominator and then can't show it.
            '1'..='9' if section.ends_in_denominator() => {
                section.refused = true;
                Token::Literal(char_at(code, index, ch))
            }
            '/' => {
                awaits_denominator = section.tokens.iter().any(Token::is_place);
                Token::Slash
            }
            '"' => {
                let closing = chars.by_ref().find(|&(_, next)| next == '"');
                let end = closing.map_or(code.len(), |(at, _)| at);
                Token::Literal(&code[index + 1..end])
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
                Token::Literal("")
            }
            // Colors and conditions change no characters; a currency tag writes its symbol.
            '[' => {
                let rest = &code[index + 1..];
                let inside = rest.split_once(']').map_or(rest, |(inside, _)| inside);
                if elapsed_unit(inside.as_bytes()).is_some() {
                    return None;
                }

                chars.by_ref().find(|&(_, next)| next == ']');
                match bracket_symbol(inside) {
                    "" => continue,
                    symbol => Token::Literal(symbol),
                }
            }
            // A second exponent is text. TEXT refuses such a code, but a cell can have it.
            'E' | 'e'
                if matches!(chars.peek(), Some((_, '+' | '-'))) && !section.has_exponent() =>
            {
                Token::Exponent {
                    always_signed: chars.next().map(|(_, sign)| sign) == Some('+'),
                }
            }
            'G' | 'g' if starts_with_general(&code[index..]) => {
                chars.nth(GENERAL.len() - 2);
                Token::General
            }
            'A' | 'a' if starts_date_word(&code.as_bytes()[index..]) => return None,
            _ if is_date_letter(ch) => return None,
            _ => Token::Literal(char_at(code, index, ch)),
        };
        if section.tokens.is_empty() {
            // Not before: a date's section ends above, without a token.
            section.tokens.reserve(code.len());
        }
        section.tokens.push(token);
    }
    settle_commas(&mut section);
    Some(section)
}

/// `A/P`, `AM/PM`, and `aaa`, the name of the day.
fn starts_date_word(code: &[u8]) -> bool {
    const DAY_NAME: &[u8] = b"aaa";
    let is_day_name = code
        .get(..DAY_NAME.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(DAY_NAME));
    is_day_name || meridiem_len(code) > 0
}

pub(super) const GENERAL: &str = "General";

#[must_use]
pub fn starts_with_general(code: &str) -> bool {
    code.get(..GENERAL.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(GENERAL))
}

/// Returns `€` for `[$€-407]` and `CHF` for `[$CHF]`; empty for a locale tag alone (`[$-407]`) and
/// for any other bracket.
fn bracket_symbol(content: &str) -> &str {
    let Some(tag) = content.strip_prefix('$') else {
        return "";
    };
    tag.split_once('-').map_or(tag, |(symbol, _)| symbol)
}

#[derive(Clone, Copy, PartialEq)]
enum CommaMeaning {
    /// After text, or before every other token.
    Text,
    /// Between whole digits.
    Group,
    /// Right behind the last whole digit, or the last digit of all (`#,##0.0,,`).
    Thousands,
    /// Right behind the denominator of a fraction.
    Refused,
    Nothing,
}

/// Where the parts of a section end that give a comma its meaning.
struct CommaPlaces {
    whole_end: usize,
    last_whole: Option<usize>,
    last: Option<usize>,
    denominator_end: Option<usize>,
    /// Neither an exponent nor a fraction, which divide nothing.
    can_scale: bool,
}

impl CommaPlaces {
    fn of(tokens: &[Token<'_>]) -> Self {
        let slash = tokens.iter().position(|token| *token == Token::Slash);
        let exponent = tokens
            .iter()
            .position(|token| matches!(token, Token::Exponent { .. }));
        let point = tokens.iter().position(|token| *token == Token::Point);
        let whole_end = [slash, exponent, point]
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(tokens.len());

        Self {
            whole_end,
            last_whole: tokens[..whole_end].iter().rposition(Token::is_place),
            last: tokens.iter().rposition(Token::is_place),
            denominator_end: slash.and_then(|at| {
                let start = at + tokens[at..].iter().position(Token::is_place)?;
                let places = tokens[start..].iter().take_while(|token| token.is_place());
                Some(start + places.count())
            }),
            can_scale: slash.is_none() && exponent.is_none(),
        }
    }

    /// The meaning of the comma at `index`, whose neighbors that aren't commas are `before` and
    /// `after`.
    fn meaning(
        &self,
        index: usize,
        before: Option<Token<'_>>,
        after: Option<Token<'_>>,
    ) -> CommaMeaning {
        if !before.is_some_and(|token| token.takes_comma()) {
            return CommaMeaning::Text;
        }
        let is_behind_whole = Some(index) > self.last_whole && index < self.whole_end;
        if self.denominator_end == Some(index) {
            CommaMeaning::Refused
        } else if is_behind_whole || Some(index) > self.last {
            if self.can_scale {
                CommaMeaning::Thousands
            } else {
                CommaMeaning::Nothing
            }
        } else if index < self.whole_end && after.is_some_and(|token| token.is_place()) {
            CommaMeaning::Group
        } else {
            CommaMeaning::Nothing
        }
    }
}

/// Removes the commas that write nothing. Of several commas of text in a row, one is shown.
fn settle_commas(section: &mut Section<'_>) {
    let tokens = &mut section.tokens;
    if !tokens.iter().any(|token| matches!(token, Token::Comma)) {
        return;
    }

    let places = CommaPlaces::of(tokens);
    let mut before = None;
    let mut kept = 0;
    for index in 0..tokens.len() {
        let token = tokens[index];
        if token == Token::Comma {
            let after = tokens[index..].iter().find(|next| **next != Token::Comma);
            match places.meaning(index, before, after.copied()) {
                CommaMeaning::Text if tokens[..index].last() != Some(&Token::Comma) => {
                    tokens[kept] = token;
                    kept += 1;
                }
                CommaMeaning::Text | CommaMeaning::Nothing => {}
                CommaMeaning::Group => section.grouped = true,
                CommaMeaning::Thousands => section.thousands_scale += 1,
                CommaMeaning::Refused => section.refused = true,
            }
        } else {
            before = Some(token);
            tokens[kept] = token;
            kept += 1;
        }
    }
    tokens.truncate(kept);
}
