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
}

impl<'a> Pieces<'a> {
    #[must_use]
    pub const fn of(code: &'a [u8]) -> Self {
        Self { code, at: 0 }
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
}

impl Iterator for Pieces<'_> {
    type Item = (usize, Piece);

    fn next(&mut self) -> Option<(usize, Piece)> {
        let start = self.at;
        let byte = *self.code.get(start)?;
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
            b'[' => match self.until(behind, b']') {
                Some(inside) => {
                    let end = inside.end + 1;
                    (Piece::Bracket(inside), end)
                }
                None => (Piece::OpenBracket, behind),
            },
            b';' => (Piece::SectionEnd, behind),
            _ => (Piece::Character(byte), self.character(start).end),
        };
        self.at = end;
        Some((start, piece))
    }
}

/// What stands in the brackets of a code, in order.
pub fn brackets(code: &str) -> impl Iterator<Item = &str> {
    Pieces::of(code.as_bytes()).filter_map(|(_, piece)| match piece {
        Piece::Bracket(inside) => Some(&code[inside]),
        Piece::Text(_)
        | Piece::Gap(_)
        | Piece::Fill(_)
        | Piece::OpenBracket
        | Piece::SectionEnd
        | Piece::Character(_) => None,
    })
}

#[cfg(test)]
mod tests {
    use super::{Piece, Pieces};

    fn pieces(code: &str) -> Vec<Piece> {
        Pieces::of(code.as_bytes())
            .map(|(_, piece)| piece)
            .collect()
    }

    /// Recorded in Excel 16.0.20625: `0_;;-0` has two sections, and `0\;;-0` shows a semicolon.
    #[test]
    fn a_semicolon_behind_a_gap_a_fill_or_a_backslash_ends_no_section() {
        for (code, taken) in [
            ("0_;;-0", Piece::Gap(2..3)),
            ("0*;;-0", Piece::Fill(2..3)),
            ("0\\;;-0", Piece::Text(2..3)),
            ("0\";\";-0", Piece::Text(2..3)),
        ] {
            let found = pieces(code);
            assert_eq!(found[1], taken, "{code}");
            assert_eq!(found[2], Piece::SectionEnd, "{code}");
            assert_eq!(found.len(), 5, "{code}");
        }
    }

    #[test]
    fn a_code_that_stops_in_the_middle_still_has_pieces() {
        assert_eq!(pieces("0_"), [Piece::Character(b'0'), Piece::Gap(2..2)]);
        assert_eq!(pieces("\\"), [Piece::Text(1..1)]);
        assert_eq!(pieces("\"km"), [Piece::Text(1..3)]);
        assert_eq!(pieces("[h"), [Piece::OpenBracket, Piece::Character(b'h')]);
    }

    #[test]
    fn a_long_character_is_one_piece() {
        assert_eq!(pieces("_€é"), [Piece::Gap(1..4), Piece::Character(0xC3)]);
    }
}
