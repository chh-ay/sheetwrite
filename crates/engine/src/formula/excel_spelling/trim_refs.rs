//! Trim references in XLSX spelling. Excel stores `A1:.B9`, `A1.:B9` and
//! `A1.:.B9` as calls of `_xlfn._TRO_TRAILING`, `_xlfn._TRO_LEADING` and
//! `_xlfn._TRO_ALL` around the range, with its sheet inside the call
//! (`_xlfn._TRO_ALL(Data!A1:B9)`), in cells and in defined names alike
//! (verified in Excel 16.0.20625). Typing such a call is refused, so only
//! the operators make one.

use crate::formula::Tok;
use crate::formula::TrimEdges;
use crate::formula_help::Spanned;

const FUTURE_PREFIX: &str = "_xlfn.";
const EVERY_EDGES: [TrimEdges; 3] = [TrimEdges::Leading, TrimEdges::Trailing, TrimEdges::Both];

/// A trim reference written again: the bytes of the source it replaces and
/// its text in the other spelling.
pub(super) struct Respelled {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) text: String,
}

fn tok<'t, 's>(tokens: &'t [Spanned<'s>], index: usize) -> Option<&'t Tok<'s>> {
    tokens.get(index).and_then(|token| token.tok.as_ref().ok())
}

/// The trim edges of the XLSX function `name`, such as `_xlfn._TRO_ALL`.
fn edges_named(name: &str) -> Option<TrimEdges> {
    let prefix = name.get(..FUTURE_PREFIX.len())?;
    let bare = name.get(FUTURE_PREFIX.len()..)?;
    if !prefix.eq_ignore_ascii_case(FUTURE_PREFIX) {
        return None;
    }
    EVERY_EDGES
        .into_iter()
        .find(|edges| edges.excel_name().eq_ignore_ascii_case(bare))
}

/// The byte where the reference whose first end is token `first` starts:
/// at its sheet, and at the workbook before the sheet, when it names them.
fn qualified_start(tokens: &[Spanned<'_>], first: usize) -> Option<usize> {
    let mut start = first;
    let names_sheet = start >= 2
        && matches!(tok(tokens, start - 1), Some(Tok::Bang))
        && matches!(tok(tokens, start - 2), Some(Tok::Ident(..)));
    if names_sheet {
        start -= 2;
        if start >= 1 && matches!(tok(tokens, start - 1), Some(Tok::Structured(_))) {
            start -= 1;
        }
    }
    tokens.get(start).map(|token| token.start)
}

/// The trim reference whose operator is token `operator` as Excel stores
/// it: `Data!A1.:.B9` as `_xlfn._TRO_ALL(Data!A1:B9)`.
pub(super) fn trim_ref_to_xlsx(
    source: &str,
    tokens: &[Spanned<'_>],
    operator: usize,
) -> Option<Respelled> {
    let Some(Tok::TrimColon(edges)) = tok(tokens, operator) else {
        return None;
    };
    let first = operator.checked_sub(1)?;
    let start = qualified_start(tokens, first)?;
    let first_end = tokens.get(first)?.end;
    let last = tokens.get(operator + 1)?;
    let range_start = source.get(start..first_end)?;
    let range_end = source.get(last.start..last.end)?;
    let mut text = String::with_capacity(source.len());
    text.push_str(FUTURE_PREFIX);
    text.push_str(edges.excel_name());
    text.push('(');
    text.push_str(range_start);
    text.push(':');
    text.push_str(range_end);
    text.push(')');
    Some(Respelled {
        start,
        end: last.end,
        text,
    })
}

/// The call `_xlfn._TRO_ALL(Data!A1:B9)` at token `function` as the trim
/// reference it stores, `Data!A1.:.B9`; `None` for any other call and for a
/// call whose argument is not one range.
pub(super) fn trim_ref_from_xlsx(
    source: &str,
    tokens: &[Spanned<'_>],
    function: usize,
) -> Option<Respelled> {
    let Some(Tok::Ident(name, false)) = tok(tokens, function) else {
        return None;
    };
    let edges = edges_named(name)?;
    if !matches!(tok(tokens, function + 1), Some(Tok::LParen)) {
        return None;
    }
    let argument = function + 2;
    let close = (argument..tokens.len()).find(|&index| {
        matches!(
            tok(tokens, index),
            Some(Tok::RParen | Tok::LParen | Tok::Comma)
        )
    })?;
    if !matches!(tok(tokens, close), Some(Tok::RParen)) {
        return None;
    }
    let colon = (argument..close).find(|&index| matches!(tok(tokens, index), Some(Tok::Colon)))?;
    let (open, separator, closing) = (
        tokens.get(function + 1)?,
        tokens.get(colon)?,
        tokens.get(close)?,
    );
    let mut text = String::with_capacity(closing.end - open.end);
    text.push_str(source.get(open.end..separator.start)?.trim());
    text.push_str(edges.operator());
    text.push_str(source.get(separator.end..closing.start)?.trim());
    Some(Respelled {
        start: tokens.get(function)?.start,
        end: closing.end,
        text,
    })
}
