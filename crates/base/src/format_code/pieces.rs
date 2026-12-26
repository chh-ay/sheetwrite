//! The one place that knows how a format code is written: what quotes, `\`, `_`, `*` and brackets
//! take with them. Everything that reads a code goes through its pieces.

use std::ops::Range;

/// A part of a code, with the bytes of what it's about. Every range falls between characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    /// Shown as it is: the inside of quotes, or the character behind a `\`. Empty when a `\` ends
    /// the code. Quotes without an end go to the end of the code.
    Text(Range<usize>),
    /// `_` and the character that the gap is as wide as, also a `;`. Empty at the end of the code.
    Gap(Range<usize>),
    /// `*` and the character that fills the cell, also a `;`. Empty at the end of the code.
    Fill(Range<usize>),
    /// The inside of `[…]`: a color, a condition, a currency, a language or an elapsed time.
    Bracket(Range<usize>),
    /// A `[` without its end.
    OpenBracket,
    /// The `;` between two sections.
    SectionEnd,
    /// Any other character, whose meaning depends on its neighbors. It's the first byte.
    Character(u8),
}

/// The pieces of a code in order, each with the place where it starts.
#[derive(Clone, Debug)]
pub struct Pieces<'a> {
    code: &'a [u8],
    at: usize,
    /// A search has reached the end without a `]`, so no later `[` has one, either. A code of many `[`
    /// is searched once.
    lacks_bracket_end: bool,
}

impl<'a> Pieces<'a> {
    #[must_use]
    pub const fn of(code: &'a [u8]) -> Self {
        Self {
            code,
            at: 0,
            lacks_bracket_end: false,
        }
    }

    /// The pieces of a code with a `mark` in it, and none of any other. For a question about that
    /// mark: TEXT asks several of them for every number, and most codes have few marks.
    #[must_use]
    pub fn of_code_with(mark: u8, code: &'a [u8]) -> Self {
        Self::of(if code.contains(&mark) { code } else { &[] })
    }

    /// Where the next piece starts.
    #[must_use]
    pub const fn at(&self) -> usize {
        self.at
    }

    /// Goes on at `at`, behind a word that a reader has taken whole, such as `General`.
    pub const fn skip_to(&mut self, at: usize) {
        self.at = at;
    }

    /// The character at `start` as a range, or an empty one at the end of the code.
    fn character(&self, start: usize) -> Range<usize> {
        let rest = self.code.get(start + 1..).unwrap_or_default();
        // The bytes of a character behind its first one start with the bits `10`.
        let more = rest.iter().take_while(|&&byte| byte & 0xC0 == 0x80).count();
        start..(start + 1 + more).min(self.code.len())
    }

    /// The bytes from `start` up to `end`, and where the code goes on behind it.
    fn until(&self, start: usize, end: u8) -> Option<Range<usize>> {
        let length = self.code[start..].iter().position(|&byte| byte == end)?;
        Some(start..start + length)
    }

    /// The piece that starts at `start` with `byte`: a mark, or a character of several bytes.
    fn take_long(&mut self, start: usize, byte: u8) -> Piece {
        let behind = start + 1;

        let (piece, end) = match byte {
            b'"' => match self.until(behind, b'"') {
                Some(inside) => {
                    let end = inside.end + 1;
                    (Piece::Text(inside), end)
                }
                None => (Piece::Text(behind..self.code.len()), self.code.len()),
            },
            b'\\' | b'_' | b'*' => {
                let taken = self.character(behind);
                let end = taken.end;
                let piece = match byte {
                    b'\\' => Piece::Text(taken),
                    b'_' => Piece::Gap(taken),
                    _ => Piece::Fill(taken),
                };
                (piece, end)
            }
            b'[' if self.lacks_bracket_end => (Piece::OpenBracket, behind),
            b'[' => {
                if let Some(inside) = self.until(behind, b']') {
                    let end = inside.end + 1;
                    (Piece::Bracket(inside), end)
                } else {
                    self.lacks_bracket_end = true;
                    (Piece::OpenBracket, behind)
                }
            }
            b';' => (Piece::SectionEnd, behind),
            _ => (Piece::Character(byte), self.character(start).end),
        };

        self.at = end;
        piece
    }
}

impl Iterator for Pieces<'_> {
    type Item = (usize, Piece);

    #[inline]
    fn next(&mut self) -> Option<(usize, Piece)> {
        let start = self.at;
        let byte = *self.code.get(start)?;
        let is_long = !byte.is_ascii() || matches!(byte, b'"' | b'\\' | b'_' | b'*' | b'[' | b';');
        if is_long {
            return Some((start, self.take_long(start, byte)));
        }

        self.at = start + 1;
        Some((start, Piece::Character(byte)))
    }
}

/// What stands in the brackets of a code, in order.
pub fn brackets(code: &str) -> impl Iterator<Item = &str> {
    Pieces::of_code_with(b'[', code.as_bytes()).filter_map(|(_, piece)| match piece {
        Piece::Bracket(inside) => Some(&code[inside]),
        Piece::Text(_)
        | Piece::Gap(_)
        | Piece::Fill(_)
        | Piece::OpenBracket
        | Piece::SectionEnd
        | Piece::Character(_) => None,
    })
}
