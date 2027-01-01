//! A section of a number format as tokens.

use super::date_parts::{elapsed_unit, meridiem_len};
use super::is_date_letter;
use super::pieces::{Piece, Pieces};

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
    /// The number that `rest` starts with, the 16 of `?/16`, and its length. A place right behind it
    /// is taken by Excel, which then can't show it.
    fn read_denominator(&mut self, rest: &str) -> Option<(Token<'static>, usize)> {
        let end = rest.find(|next: char| !next.is_ascii_digit());
        let (digits, behind) = rest.split_at(end.unwrap_or(rest.len()));
        self.refused |= behind.starts_with(['0', '#', '?']);
        let written = digits.parse().ok()?;
        Some((Token::Denominator(written), digits.len()))
    }
}

/// How far the tokens have come behind the last slash.
#[derive(Clone, Copy, PartialEq)]
enum BehindSlash {
    /// There is no slash, or its denominator is over.
    Nothing,
    /// Text at most.
    Slash,
    /// The places of a denominator, right up to here.
    Places,
}

/// What a token has to know about those before it, so that none is looked at twice.
struct Before {
    slash: BehindSlash,
    has_place: bool,
    has_exponent: bool,
}

impl Before {
    const START: Self = Self {
        slash: BehindSlash::Nothing,
        has_place: false,
        has_exponent: false,
    };

    /// Whether a written denominator can follow, as the 16 of `?/16`.
    const fn awaits_denominator(&self) -> bool {
        self.has_place && matches!(self.slash, BehindSlash::Slash)
    }

    fn add(&mut self, token: Token<'_>) {
        self.slash = match self.slash {
            _ if token == Token::Slash => BehindSlash::Slash,
            BehindSlash::Slash | BehindSlash::Places if token.is_place() => BehindSlash::Places,
            BehindSlash::Slash if token.written_denominator().is_none() => BehindSlash::Slash,
            BehindSlash::Nothing | BehindSlash::Slash | BehindSlash::Places => BehindSlash::Nothing,
        };
        self.has_place |= token.is_place();
        self.has_exponent |= matches!(token, Token::Exponent { .. });
    }
}

/// `None` when the section is one of a date or time, or can't be read.
#[must_use]
pub fn parse_section(code: &str) -> Option<Section<'_>> {
    let bytes = code.as_bytes();
    let mut section = Section::default();
    let mut pieces = Pieces::of(bytes);
    let mut before = Before::START;

    while let Some((start, piece)) = pieces.next() {
        let token = match piece {
            // A `\` at the end of the code.
            Piece::Text(text) if text.is_empty() && bytes[start] == b'\\' => return None,
            Piece::Text(text) => Token::Literal(&code[text]),
            Piece::Gap(_) => Token::Literal(" "),
            Piece::Fill(_) => Token::Literal(""),
            Piece::Bracket(inside) => match bracket_symbol(&code[inside])? {
                "" => continue,
                symbol => Token::Literal(symbol),
            },
            Piece::OpenBracket => {
                let symbol = bracket_symbol(&code[start + 1..])?;
                pieces.skip_to(code.len());
                Token::Literal(symbol)
            }
            Piece::SectionEnd => Token::Literal(";"),
            Piece::Character(byte) => match byte {
                b'0' | b'#' | b'?' => Token::Digit(char::from(byte)),
                b'1'..=b'9' if before.awaits_denominator() => {
                    let (denominator, length) = section.read_denominator(&code[start..])?;
                    pieces.skip_to(start + length);
                    denominator
                }
                b'.' => Token::Point,
                b'%' => Token::Percent,
                b',' => Token::Comma,
                // Excel takes a digit behind the places of a denominator and then can't show it.
                b'1'..=b'9' if before.slash == BehindSlash::Places => {
                    section.refused = true;
                    Token::Literal(&code[start..pieces.at()])
                }
                b'/' => Token::Slash,
                // A second exponent is text. TEXT refuses such a code, but a cell can have it.
                b'E' | b'e'
                    if matches!(bytes.get(pieces.at()), Some(b'+' | b'-'))
                        && !before.has_exponent =>
                {
                    let sign = pieces.at();
                    pieces.skip_to(sign + 1);
                    Token::Exponent {
                        always_signed: bytes[sign] == b'+',
                    }
                }
                b'G' | b'g' if starts_with_general(&code[start..]) => {
                    pieces.skip_to(start + GENERAL.len());
                    Token::General
                }
                b'A' | b'a' if starts_date_word(&bytes[start..]) => return None,
                _ if is_date_letter(byte) => return None,
                _ => Token::Literal(&code[start..pieces.at()]),
            },
        };

        if section.tokens.is_empty() {
            // Not before: a date's section ends above, without a token.
            section.tokens.reserve(code.len());
        }
        before.add(token);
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

/// What a bracket shows: `€` for `[$€-407]`, `CHF` for `[$CHF]`, and nothing for a language alone
/// (`[$-407]`), a color or a condition. `None` for an elapsed time, which numbers don't have.
pub(super) fn bracket_symbol(inside: &str) -> Option<&str> {
    if elapsed_unit(inside.as_bytes()).is_some() {
        return None;
    }

    let tag = inside.strip_prefix('$').unwrap_or_default();
    Some(tag.split_once('-').map_or(tag, |(symbol, _)| symbol))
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
    // Where the next token that is no comma stands, found once for all commas in a row.
    let mut after = 0;
    let mut kept = 0;
    for index in 0..tokens.len() {
        let token = tokens[index];
        if token == Token::Comma {
            if after < index {
                let commas = tokens[index..]
                    .iter()
                    .take_while(|next| **next == Token::Comma);
                after = index + commas.count();
            }
            match places.meaning(index, before, tokens.get(after).copied()) {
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
