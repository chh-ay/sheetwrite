//! The tokens of a formula with their places in its text, also of an incomplete one.

use super::{lex_token, Tok};

/// One token of [`lex_tolerant`] and its byte span in the source.
pub(crate) struct Spanned<'a> {
    /// The token, or the lexer's message for text it cannot read.
    pub(crate) tok: Result<Tok<'a>, String>,
    /// Inclusive byte offset into the original formula text.
    pub(crate) start: usize,
    /// Exclusive byte offset into the original formula text.
    pub(crate) end: usize,
}

/// Where the formula starts in editor text: after leading whitespace and one
/// `=`, as `parse` reads it.
pub(crate) fn formula_start(source: &str) -> usize {
    let trimmed = source.trim_start();
    let start = source.len() - trimmed.len();

    if trimmed.starts_with('=') {
        start + 1
    } else {
        start
    }
}

/// The tokens of `source` with their spans. Unlike the parser's cursor, which
/// stops at the first lex error, it never stops: text that the lexer cannot
/// read becomes one bad token and lexing goes on after it, because the text
/// is often incomplete while the user types. Intersection operators are
/// tokens here, as for the parser.
pub(crate) fn lex_tolerant(source: &str) -> Vec<Spanned<'_>> {
    // Room for 95% of the formulas in two large real workbooks, so that the
    // list seldom grows. Their tokens are 7 bytes long on average.
    let mut tokens: Vec<Spanned<'_>> = Vec::with_capacity(source.len().div_ceil(3));
    let mut index = formula_start(source);

    while index < source.len() {
        let start = index;
        let previous = tokens.last().and_then(|token| token.tok.as_ref().ok());
        let tok = match lex_token(source, &mut index, previous) {
            Ok(None) => continue,
            Ok(Some(tok)) => Ok(tok),
            Err(message) => {
                // An unknown character is not consumed: skip that one character.
                if index == start {
                    index += source[start..].chars().next().map_or(1, char::len_utf8);
                }
                Err(message)
            }
        };
        tokens.push(Spanned {
            tok,
            start,
            end: index,
        });
    }

    tokens
}
