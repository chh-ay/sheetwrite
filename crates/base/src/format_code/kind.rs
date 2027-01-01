//! The kind of a number format, as Excel tells them apart when a text brings a format of its own.

use super::pieces::{Piece, Pieces};
use super::tokens::bracket_symbol;
use super::NumberForm;

/// Of two kinds in one code, the later one here wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FormatKind {
    /// `0.00`, and every other code that none of the rest fits.
    Plain,
    Scientific,
    Fraction,
    Currency,
    /// It fills the cell between the sign and the number.
    Accounting,
    Percent,
    Time,
    Date,
}

impl FormatKind {
    #[must_use]
    pub fn of_code(code: &str) -> Self {
        match NumberForm::of_code(code) {
            NumberForm::Date => Self::Date,
            NumberForm::Time => Self::Time,
            NumberForm::Percent => Self::Percent,
            NumberForm::Decimal => Pieces::of(code.as_bytes())
                .map(|(start, piece)| Self::of_piece(code, start, piece))
                .max()
                .unwrap_or(Self::Plain),
        }
    }

    fn of_piece(code: &str, start: usize, piece: Piece) -> Self {
        let is_currency = match piece {
            Piece::Fill(_) => return Self::Accounting,
            Piece::Character(b'/') => return Self::Fraction,
            Piece::Character(b'E' | b'e') if code[start + 1..].starts_with(['+', '-']) => {
                return Self::Scientific;
            }
            Piece::Character(_) => code[start..].starts_with(is_currency_sign),
            Piece::Text(text) => code[text].contains(is_currency_sign),
            Piece::Bracket(inside) => {
                bracket_symbol(&code[inside]).is_some_and(|symbol| !symbol.is_empty())
            }
            Piece::Gap(_) | Piece::OpenBracket | Piece::SectionEnd => false,
        };
        if is_currency {
            Self::Currency
        } else {
            Self::Plain
        }
    }
}

const fn is_currency_sign(sign: char) -> bool {
    matches!(sign, '$' | '¢'..='¥' | '\u{20a0}'..='\u{20cf}')
}
