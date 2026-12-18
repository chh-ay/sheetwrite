//! Tokens of formula text.

use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Tok<'a> {
    Num(f64),
    Str(String),
    Ident(Cow<'a, str>, bool),
    Structured(String),
    Op(char),
    LParen,
    RParen,
    Comma,
    Semicolon,
    LBrace,
    RBrace,
    Colon,
    /// `:.`, `.:` or `.:.` between two ends of a range: the trim reference
    /// operators. Spaces may stand around it, as around `:`, but not inside.
    TrimColon(TrimEdges),
    Bang,
    Cmp(CmpOp),
    Error(FormulaError),
    /// The `#` after a cell reference: the whole spill of that anchor.
    Hash,
    /// Spaces between two references: the intersection operator.
    Intersect,
    /// The end of the text. Only the syntax check of formula help adds it
    /// (`first_parse_error`), so that an error can tell a missing token from
    /// a wrong one. The lexer never produces it.
    End,
}

/// Error constants a formula can contain. `#REF!` parses as an invalid
/// reference; the others parse as error constants. Excel refuses `#SPILL!`
/// and `#CALC!` in a formula, though a cell can hold them (verified in Excel
/// 16.0.20625).
const ERROR_LITERALS: [(&str, FormulaError); 8] = [
    ("#DIV/0!", FormulaError::DivZero),
    ("#NULL!", FormulaError::Null),
    ("#VALUE!", FormulaError::Value),
    ("#REF!", FormulaError::Ref),
    ("#NAME?", FormulaError::Name),
    ("#NUM!", FormulaError::Num),
    ("#N/A", FormulaError::Na),
    ("#GETTING_DATA", FormulaError::Loading),
];

fn quoted_token(
    source: &str,
    index: &mut usize,
    quote: u8,
    unterminated: &str,
) -> Result<String, String> {
    let bytes = source.as_bytes();
    *index += 1;
    let mut segment = *index;
    let mut value = String::new();
    loop {
        if *index >= bytes.len() {
            return Err(unterminated.into());
        }
        if bytes[*index] != quote {
            *index += 1;
            continue;
        }

        value.push_str(&source[segment..*index]);
        if bytes.get(*index + 1) == Some(&quote) {
            value.push(quote as char);
            *index += 2;
            segment = *index;
        } else {
            *index += 1;
            return Ok(value);
        }
    }
}

/// What the last token means for spaces after it: they can be the
/// intersection operator only after a token that can end a reference.
#[derive(Clone, Copy)]
pub(crate) enum ReferenceEdge {
    /// Not a reference end: a separator, an operator or the start.
    None,
    /// A name: a reference end unless `(` follows, which makes it a call.
    Name,
    /// `)`, a table reference, a spill `#` or `#REF!`.
    Reference,
}

impl ReferenceEdge {
    /// `#REF!` is a reference operand too: a deleted operand serializes as
    /// it, and the formula must parse back to the same intersection.
    pub(crate) const fn after(previous: Option<&Tok<'_>>) -> Self {
        match previous {
            Some(Tok::Ident(..)) => Self::Name,
            Some(Tok::RParen | Tok::Structured(_) | Tok::Hash | Tok::Error(FormulaError::Ref)) => {
                Self::Reference
            }
            _ => Self::None,
        }
    }
}

/// Whether spaces between a token with `edge` and `rest` are the
/// intersection operator: they follow a token that can end a reference and
/// precede one that can start one. Spaces around other operators, after
/// separators and before `)` stay insignificant. A name followed by spaces
/// and `(` is a function call, not an intersection between a named range and
/// a parenthesized reference.
fn separates_references(edge: ReferenceEdge, rest: &str) -> bool {
    const DELETED_REFERENCE: &str = "#REF!";

    let Some(next) = rest.chars().next() else {
        return false;
    };
    let ends_reference = match edge {
        ReferenceEdge::Name => next != '(',
        ReferenceEdge::Reference => true,
        ReferenceEdge::None => false,
    };
    let starts_reference = next.is_alphabetic()
        || matches!(next, '$' | '_' | '\\' | '\'' | '(')
        || rest
            .get(..DELETED_REFERENCE.len())
            .is_some_and(|text| text.eq_ignore_ascii_case(DELETED_REFERENCE));
    ends_reference && starts_reference
}

/// Reads the number at `*index`: digits with one optional decimal point, then
/// an optional exponent (`E3`, `e-3`, `E+03`). An `E` without exponent digits
/// is left for the next token.
fn number_token(source: &str, index: &mut usize) -> Result<f64, String> {
    let bytes = source.as_bytes();
    let start = *index;
    let mut saw_decimal = false;
    while let Some(&byte) = bytes.get(*index) {
        if byte == b'.' {
            // A second dot ends the number, and so does the dot that starts
            // the trim operator of a row range (`1.:3`).
            if saw_decimal || bytes.get(*index + 1) == Some(&b':') {
                break;
            }
            saw_decimal = true;
        } else if !byte.is_ascii_digit() {
            break;
        } else {
            // A digit: the number goes on.
        }
        *index += 1;
    }

    if matches!(bytes.get(*index), Some(b'e' | b'E')) {
        let signed = matches!(bytes.get(*index + 1), Some(b'+' | b'-'));
        let digits_start = *index + 1 + usize::from(signed);
        if bytes.get(digits_start).is_some_and(u8::is_ascii_digit) {
            *index = digits_start;
            while bytes.get(*index).is_some_and(u8::is_ascii_digit) {
                *index += 1;
            }
        }
    }

    let number = &source[start..*index];
    if number.len() <= EXACT_INTEGER_DIGITS && number.bytes().all(|byte| byte.is_ascii_digit()) {
        let integer = number
            .bytes()
            .fold(0u64, |value, digit| value * 10 + u64::from(digit - b'0'));
        return Ok(integer as f64);
    }
    crate::convert::excel_decimal(number)
        .filter(|value| *value <= EXCEL_LARGEST_LITERAL)
        .ok_or_else(|| format!("{number} is not a valid number."))
}

/// Excel refuses a formula whose number is larger: `=1E308` does not enter,
/// and a file holding it does not open in Excel 16. The bound also rejects
/// infinity; a literal is never negative or NaN.
const EXCEL_LARGEST_LITERAL: f64 = 9.999_999_999_999_99e307;

/// Most digits of a whole number that reads as an exact `f64` (below 2^53),
/// the same value the decimal parser gives. Most numbers in formulas are
/// short whole numbers, and the decimal parser costs several times more.
const EXACT_INTEGER_DIGITS: usize = 15;

/// The token of a one-byte operator or separator. `@` is the implicit
/// intersection operator of `=@A1:A10`; the `@` of `[@Col]` belongs to the
/// table reference token, which `structured_token` reads whole.
const fn punctuation_token(byte: u8) -> Option<Tok<'static>> {
    Some(match byte {
        b'+' | b'-' | b'*' | b'/' | b'^' | b'&' | b'%' | b'@' => Tok::Op(byte as char),
        b'(' => Tok::LParen,
        b')' => Tok::RParen,
        b',' => Tok::Comma,
        b';' => Tok::Semicolon,
        b'{' => Tok::LBrace,
        b'}' => Tok::RBrace,
        b':' => Tok::Colon,
        b'!' => Tok::Bang,
        b'#' => Tok::Hash,
        _ => return None,
    })
}

/// Reads the token at `*index` and moves `*index` past it. Whitespace gives
/// `Ok(None)`, except where it is the intersection operator after `previous`.
/// The parser's cursor and every other reader of formula text lex with this
/// one step, so they cannot disagree about where a token ends. After an
/// error, `*index` is past the bad text when its end is known: an open quote
/// or bracket runs to the end of `source`; an unknown character is not consumed.
#[inline(always)]
pub(crate) fn lex_token<'a>(
    source: &'a str,
    index: &mut usize,
    previous: Option<&Tok<'a>>,
) -> Result<Option<Tok<'a>>, String> {
    lex_token_after(source, index, ReferenceEdge::after(previous))
}

/// [`lex_token`] after a token with `edge`.
#[inline(always)]
fn lex_token_after<'a>(
    source: &'a str,
    index: &mut usize,
    edge: ReferenceEdge,
) -> Result<Option<Tok<'a>>, String> {
    let bytes = source.as_bytes();
    let byte = bytes[*index];

    let tok = if byte.is_ascii_whitespace() {
        while bytes.get(*index).is_some_and(u8::is_ascii_whitespace) {
            *index += 1;
        }
        if !separates_references(edge, &source[*index..]) {
            return Ok(None);
        }
        Tok::Intersect
    } else if byte == b'"' {
        Tok::Str(quoted_token(
            source,
            index,
            b'"',
            "Add \" to close the text.",
        )?)
    } else if byte.is_ascii_digit()
        || (byte == b'.' && bytes.get(*index + 1).is_some_and(u8::is_ascii_digit))
    {
        Tok::Num(number_token(source, index)?)
    } else if byte == b'\'' {
        Tok::Ident(
            Cow::Owned(quoted_token(
                source,
                index,
                b'\'',
                "Add ' to close the sheet name.",
            )?),
            true,
        )
    } else if let Some((literal, error)) = (byte == b'#')
        .then(|| {
            ERROR_LITERALS.iter().find(|(literal, _)| {
                bytes[*index..]
                    .get(..literal.len())
                    .is_some_and(|text| text.eq_ignore_ascii_case(literal.as_bytes()))
            })
        })
        .flatten()
    {
        *index += literal.len();
        Tok::Error(*error)
    } else if byte == b'[' {
        Tok::Structured(structured_token(source, index)?)
    } else if byte == b'$'
        || byte == b'_'
        || byte == b'\\'
        || byte.is_ascii_alphabetic()
        || (!byte.is_ascii()
            && source[*index..]
                .chars()
                .next()
                .is_some_and(char::is_alphabetic))
    {
        ident_token(source, index)
    } else if byte == b'<' || byte == b'>' || byte == b'=' {
        comparison_token(bytes, index)
    } else if let Some(tok) = punctuation_token(byte) {
        *index += 1;
        if byte == b':' && bytes.get(*index) == Some(&b'.') {
            *index += 1;
            Tok::TrimColon(TrimEdges::Trailing)
        } else {
            tok
        }
    } else if byte == b'.'
        && bytes.get(*index + 1) == Some(&b'.')
        && matches!(edge, ReferenceEdge::Name)
    {
        // `C1..C8`: Lotus's range, which Excel reads as `C1:C8`. The name
        // before it is a cell, column or row (`ident_token` ends it there).
        *index += 2;
        Tok::Colon
    } else if byte == b'.' && bytes.get(*index + 1) == Some(&b':') {
        let both = bytes.get(*index + 2) == Some(&b'.');
        *index += if both { 3 } else { 2 };
        Tok::TrimColon(if both {
            TrimEdges::Both
        } else {
            TrimEdges::Leading
        })
    } else if !byte.is_ascii() {
        // A non-ASCII byte at `index` starts a character, so there is one.
        let Some(ch) = source[*index..].chars().next() else {
            return Err("This is not expected here.".into());
        };
        if !ch.is_whitespace() {
            return Err(format!("{ch} is not allowed in a formula."));
        }
        *index += ch.len_utf8();
        return Ok(None);
    } else {
        return Err(format!("{} is not allowed in a formula.", byte as char));
    };

    Ok(Some(tok))
}

/// The name at `*index`: letters, digits, `$`, `_`, `.` and `\`. ASCII
/// bytes, which most names are, are read without decoding a character.
fn ident_token<'a>(source: &'a str, index: &mut usize) -> Tok<'a> {
    let start = *index;
    let bytes = source.as_bytes();

    while let Some(&byte) = bytes.get(*index) {
        if byte.is_ascii() {
            if !(byte.is_ascii_alphanumeric() || matches!(byte, b'$' | b'_' | b'.' | b'\\')) {
                break;
            }
            // `C1..C8`: two dots after a cell, column or row are Lotus's
            // range, as Excel reads them, and end the name there.
            if byte == b'.'
                && bytes.get(*index + 1) == Some(&b'.')
                && source
                    .get(start..*index)
                    .and_then(AreaEnd::of_name)
                    .is_some()
            {
                return Tok::Ident(Cow::Borrowed(&source[start..*index]), false);
            }
            *index += 1;
            continue;
        }

        let Some(ch) = source[*index..].chars().next() else {
            break;
        };
        if !ch.is_alphanumeric() {
            break;
        }
        *index += ch.len_utf8();
    }

    // `A1.:B9`: a dot before `:` after a cell, column or row starts the trim
    // operator; a name may end with a dot of its own.
    if bytes.get(*index) == Some(&b':')
        && *index > start + 1
        && bytes.get(*index - 1) == Some(&b'.')
        && source
            .get(start..*index - 1)
            .and_then(AreaEnd::of_name)
            .is_some()
    {
        *index -= 1;
    }

    Tok::Ident(Cow::Borrowed(&source[start..*index]), false)
}

/// `<`, `<=`, `<>`, `>`, `>=` or `=` at `*index`.
fn comparison_token(bytes: &[u8], index: &mut usize) -> Tok<'static> {
    let (op, length) = match (bytes[*index], bytes.get(*index + 1)) {
        (b'<', Some(b'=')) => (CmpOp::Le, 2),
        (b'>', Some(b'=')) => (CmpOp::Ge, 2),
        (b'<', Some(b'>')) => (CmpOp::Ne, 2),
        (b'=', _) => (CmpOp::Eq, 1),
        (b'<', _) => (CmpOp::Lt, 1),
        _ => (CmpOp::Gt, 1),
    };

    *index += length;
    Tok::Cmp(op)
}

/// The `[...]` at `*index`, nested brackets included.
fn structured_token(source: &str, index: &mut usize) -> Result<String, String> {
    let bytes = source.as_bytes();
    let start = *index;
    let mut depth = 0usize;

    while *index < bytes.len() {
        match bytes[*index] {
            b'[' => depth += 1,
            b']' => depth -= 1,
            _ => {}
        }
        *index += 1;
        if depth == 0 {
            break;
        }
    }

    if depth != 0 {
        return Err("Add ] to close the table reference.".into());
    }
    Ok(source[start..*index].to_string())
}

/// The section and column name of a table reference.
type StructuredParts<'a> = (TableSection, &'a str);

/// Splits a `[...]` table reference token.
pub(super) fn structured_parts(raw: &str) -> Result<StructuredParts<'_>, String> {
    if !raw.starts_with('[') || !raw.ends_with(']') {
        return Err("This table reference is not valid.".into());
    }
    let (section, column_name) = if raw.starts_with("[[") && raw.ends_with("]]") {
        let inner = &raw[2..raw.len() - 2];
        let Some((selector, column)) = inner.split_once("],[") else {
            return Err("Write a table reference with one section and one column.".into());
        };
        let section = if selector.eq_ignore_ascii_case("#Headers") {
            TableSection::Headers
        } else if selector.eq_ignore_ascii_case("#Totals") {
            TableSection::Totals
        } else {
            return Err("Use #Headers or #Totals as the section of a table reference.".into());
        };
        (section, column)
    } else {
        let inner = &raw[1..raw.len() - 1];
        if let Some(column) = inner.strip_prefix('@') {
            (TableSection::CurrentRow, column)
        } else {
            (TableSection::Body, inner)
        }
    };
    if column_name.is_empty() {
        return Err("Enter a column name in the table reference.".into());
    }
    Ok((section, column_name))
}

/// The size of the look-ahead ring. The parser peeks at most three tokens:
/// after the name `Sheet1`, it reads `:`, `Sheet3` and `!` to recognize
/// `Sheet1:Sheet3!`. Four is the next power of two, so the ring wraps with
/// a mask.
const LOOKAHEAD: usize = 4;

/// The parser's tokens, lexed on demand from the formula text, or read from
/// formula help's token list. Lexing stops at the first lex error, which the
/// parse reports in place of any parse error, as a separate tokenizing step
/// would.
pub(super) struct Cursor<'a> {
    source: &'a str,
    index: usize,
    /// Formula help's tokens; `None` when lexing `source`.
    tokens: Option<std::vec::IntoIter<Tok<'a>>>,
    edge: ReferenceEdge,
    ahead: [Option<Tok<'a>>; LOOKAHEAD],
    ahead_start: usize,
    ahead_len: usize,
    /// Tokens the parser has read.
    pub(super) consumed: usize,
    lex_error: Option<String>,
}

impl<'a> Cursor<'a> {
    pub(super) const fn over_text(source: &'a str) -> Self {
        Self {
            source,
            index: 0,
            tokens: None,
            edge: ReferenceEdge::None,
            ahead: [None, None, None, None],
            ahead_start: 0,
            ahead_len: 0,
            consumed: 0,
            lex_error: None,
        }
    }

    pub(super) fn over_tokens(tokens: Vec<Tok<'a>>) -> Self {
        Self {
            tokens: Some(tokens.into_iter()),
            ..Self::over_text("")
        }
    }

    fn lex_next(&mut self) -> Option<Tok<'a>> {
        if let Some(tokens) = &mut self.tokens {
            return tokens.next();
        }

        if self.lex_error.is_some() {
            return None;
        }

        while self.index < self.source.len() {
            match lex_token_after(self.source, &mut self.index, self.edge) {
                Ok(Some(tok)) => {
                    self.edge = ReferenceEdge::after(Some(&tok));
                    return Some(tok);
                }
                Ok(None) => {}
                Err(error) => {
                    self.lex_error = Some(error);
                    return None;
                }
            }
        }

        None
    }

    /// Whether `count` tokens are ahead, lexing them when needed. Out of
    /// line so each peek and read inlines only the buffered case.
    #[inline(never)]
    fn fill(&mut self, count: usize) -> bool {
        while self.ahead_len < count {
            let Some(tok) = self.lex_next() else {
                return false;
            };
            self.ahead[(self.ahead_start + self.ahead_len) & (LOOKAHEAD - 1)] = Some(tok);
            self.ahead_len += 1;
        }

        true
    }

    #[inline(never)]
    pub(super) fn peek_at(&mut self, offset: usize) -> Option<&Tok<'a>> {
        if self.ahead_len <= offset && !self.fill(offset + 1) {
            return None;
        }

        self.ahead[(self.ahead_start + offset) & (LOOKAHEAD - 1)].as_ref()
    }

    /// Out of line: the parser reads tokens at many sites, and one copy of
    /// the ring step keeps the parser small.
    #[inline(never)]
    pub(super) fn next(&mut self) -> Option<Tok<'a>> {
        if self.ahead_len == 0 && !self.fill(1) {
            return None;
        }

        let tok = self.ahead[self.ahead_start].take();
        self.ahead_start = (self.ahead_start + 1) & (LOOKAHEAD - 1);
        self.ahead_len -= 1;
        self.consumed += 1;
        tok
    }

    /// The first lex error of the text, lexing whatever the parser left.
    pub(super) fn lex_error(&mut self) -> Option<String> {
        while self.lex_error.is_none() && self.lex_next().is_some() {}
        self.lex_error.take()
    }
}
