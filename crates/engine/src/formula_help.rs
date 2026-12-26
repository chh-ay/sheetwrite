//! Formula help reads formula text while the user types it: the tokens with
//! their spans, for syntax colours, the argument guide and completion, and the
//! first syntax error. The tokens come from the parser's own lexer step
//! (`calc::lex_token`) and the error from the parser itself, so formula help
//! cannot accept or reject a formula that the engine reads differently.
//!
//! Offsets cross the boundary as UTF-16 code units, the offsets of a
//! JavaScript string and of the caret in a text field.

#[cfg(test)]
mod tests;

use crate::convert::u32_from_usize;
use crate::formula::first_parse_error;
use crate::formula::lex_token;
use crate::formula::names_used_only_locally;
use crate::formula::parse;
use crate::formula::Tok;

/// The `u32` fields per token; [`formula_tokens`] lists them.
const TOKEN_FIELDS: usize = 4;

/// What a token is. The numbers are the `kind` field of `formulaTokens`; the
/// TypeScript reader in `packages/core/src/formula-analysis.ts` lists them in
/// the same order.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum TokenKind {
    Number,
    String,
    /// `TRUE` or `FALSE` as a value; `TRUE()` is a call.
    Bool,
    ErrorLiteral,
    /// A name: a function, a cell, column or row reference, a defined name,
    /// a table or a sheet.
    Ident,
    QuotedSheet,
    StructuredRef,
    /// An arithmetic, text or comparison operator.
    Operator,
    Colon,
    Bang,
    /// The `#` of a spill reference.
    Hash,
    Comma,
    Semicolon,
    LParen,
    RParen,
    LBrace,
    RBrace,
    /// Text the lexer cannot read; see [`formula_tokens`].
    Bad,
}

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
fn formula_start(source: &str) -> usize {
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

fn token_kind(tok: &Result<Tok<'_>, String>, next: Option<&Spanned<'_>>) -> TokenKind {
    let Ok(parsed) = tok else {
        return TokenKind::Bad;
    };

    match parsed {
        Tok::Num(_) => TokenKind::Number,
        Tok::Str(_) => TokenKind::String,
        Tok::Ident(_, true) => TokenKind::QuotedSheet,
        Tok::Ident(name, false) => {
            let is_logical =
                name.eq_ignore_ascii_case("TRUE") || name.eq_ignore_ascii_case("FALSE");
            let is_value = !matches!(
                next.map(|token| &token.tok),
                Some(Ok(Tok::LParen | Tok::Bang))
            );
            if is_logical && is_value {
                TokenKind::Bool
            } else {
                TokenKind::Ident
            }
        }
        Tok::Structured(_) => TokenKind::StructuredRef,
        Tok::Op(_) | Tok::Cmp(_) => TokenKind::Operator,
        Tok::Error(_) => TokenKind::ErrorLiteral,
        Tok::Colon | Tok::TrimColon(_) => TokenKind::Colon,
        Tok::Bang => TokenKind::Bang,
        Tok::Hash => TokenKind::Hash,
        Tok::Comma => TokenKind::Comma,
        Tok::Semicolon => TokenKind::Semicolon,
        Tok::LParen => TokenKind::LParen,
        Tok::RParen => TokenKind::RParen,
        Tok::LBrace => TokenKind::LBrace,
        Tok::RBrace => TokenKind::RBrace,
        // `formula_tokens` skips an intersection, which is only whitespace,
        // and the lexer never emits `End`.
        Tok::Intersect | Tok::End => TokenKind::Bad,
    }
}

/// Converts increasing byte offsets of one string to UTF-16 offsets in one
/// pass over the string.
struct Utf16Offsets<'a> {
    source: &'a str,
    byte: usize,
    unit: usize,
}

impl<'a> Utf16Offsets<'a> {
    const fn new(source: &'a str) -> Self {
        Self {
            source,
            byte: 0,
            unit: 0,
        }
    }

    /// The UTF-16 offset of `byte`, which must not be before the last one asked.
    fn at(&mut self, byte: usize) -> u32 {
        self.unit += self.source[self.byte..byte].encode_utf16().count();
        self.byte = byte;
        u32_from_usize(self.unit)
    }
}

#[must_use]
pub fn formula_tokens(source: &str) -> Vec<u32> {
    let tokens = lex_tolerant(source);
    let mut offsets = Utf16Offsets::new(source);
    let mut packed = Vec::with_capacity(tokens.len() * TOKEN_FIELDS);
    let mut previous_end = formula_start(source);

    for (index, token) in tokens.iter().enumerate() {
        // An intersection is whitespace; the next token's `space` field shows it.
        if matches!(token.tok, Ok(Tok::Intersect)) {
            continue;
        }

        let kind = token_kind(&token.tok, tokens.get(index + 1));
        let space = u32::from(token.start > previous_end);
        packed.extend([
            kind as u32,
            offsets.at(token.start),
            offsets.at(token.end),
            space,
        ]);
        previous_end = token.end;
    }

    packed
}

/// The first syntax error of a formula, as the engine's parser finds it.
#[derive(Debug)]
pub struct FormulaSyntaxError {
    from: u32,
    to: u32,
    incomplete: bool,
    message: String,
}

impl FormulaSyntaxError {
    #[must_use]
    pub const fn from(&self) -> u32 {
        self.from
    }

    #[must_use]
    pub const fn to(&self) -> u32 {
        self.to
    }

    #[must_use]
    pub const fn incomplete(&self) -> bool {
        self.incomplete
    }

    #[must_use]
    pub fn message(&self) -> String {
        self.message.clone()
    }
}

/// A syntax error over a byte span of the formula text; [`FormulaSyntaxError`]
/// is the same error with UTF-16 offsets.
struct ByteSyntaxError {
    start: usize,
    end: usize,
    incomplete: bool,
    message: String,
}

/// The first error: a lexer error, or else a parser error.
fn first_error(source: &str) -> Option<ByteSyntaxError> {
    let tokens = lex_tolerant(source);
    let mut toks = Vec::with_capacity(tokens.len() + 1);
    let mut spans = Vec::with_capacity(tokens.len());

    for token in tokens {
        match token.tok {
            Ok(tok) => toks.push(tok),
            Err(message) => {
                let opens_run = matches!(source.as_bytes()[token.start], b'"' | b'\'' | b'[');
                return Some(ByteSyntaxError {
                    start: token.start,
                    end: token.end,
                    incomplete: opens_run && token.end == source.len(),
                    message,
                });
            }
        }
        spans.push(token.start..token.end);
    }

    toks.push(Tok::End);
    let (message, index) = first_parse_error(toks)?;
    Some(match spans.get(index) {
        Some(span) => ByteSyntaxError {
            start: span.start,
            end: span.end,
            incomplete: false,
            message,
        },
        // The parser stopped at the end marker: the text ends too early.
        None => ByteSyntaxError {
            start: source.len(),
            end: source.len(),
            incomplete: true,
            message,
        },
    })
}

/// The names that `LET` and `LAMBDA` declare in the formula and that it uses for nothing else. In
/// `=LET(x,x+1,x)` the second `x` is another name, so the list is empty.
#[must_use]
pub fn local_names(source: &str) -> Vec<String> {
    parse(source).map_or_else(|_unreadable| Vec::new(), names_used_only_locally)
}

#[must_use]
pub fn check_formula_syntax(source: &str) -> Option<FormulaSyntaxError> {
    let ByteSyntaxError {
        start,
        end,
        incomplete,
        message,
    } = first_error(source)?;
    let mut offsets = Utf16Offsets::new(source);

    Some(FormulaSyntaxError {
        from: offsets.at(start),
        to: offsets.at(end),
        incomplete,
        message,
    })
}
