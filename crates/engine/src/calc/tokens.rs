//! The tokens of a formula's text with their places in it, for whoever changes or explains the text
//! itself. The tokens come from the parser's own step, so nobody reads a formula differently.

use super::{lex_token, Tok};

/// From the first token to the one after the last.
pub(crate) type TokenSpan = (usize, usize);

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
/// `=`, as `calc::parse` reads it.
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
                    index = source.ceil_char_boundary(start + 1);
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

pub(crate) fn identifier<'a>(token: &'a Spanned<'_>) -> Option<&'a str> {
    match &token.tok {
        Ok(Tok::Ident(name, false)) => Some(name),
        _ => None,
    }
}

/// Whether the tokens from `first` to `last` are all of an argument.
pub(crate) fn is_whole_argument(tokens: &[Spanned<'_>], first: usize, last: usize) -> bool {
    let opens = first.checked_sub(1).is_some_and(|previous| {
        matches!(
            tokens[previous].tok,
            Ok(Tok::LParen | Tok::Comma | Tok::Semicolon)
        )
    });
    let closes = matches!(
        tokens.get(last + 1).map(|token| &token.tok),
        Some(Ok(Tok::RParen | Tok::Comma | Tok::Semicolon))
    );
    opens && closes
}

pub(crate) fn is_qualified(tokens: &[Spanned<'_>], index: usize) -> bool {
    matches!(
        tokens.get(index + 1).map(|token| &token.tok),
        Some(Ok(Tok::Bang | Tok::Structured(_)))
    ) || index
        .checked_sub(1)
        .is_some_and(|previous| matches!(tokens[previous].tok, Ok(Tok::Bang)))
}
