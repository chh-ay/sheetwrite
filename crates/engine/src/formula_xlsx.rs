//! Formula text to and from XLSX (OOXML) spelling: the `_xlfn.`, `_xlws.`,
//! `_xlpm.` and `_xleta.` prefixes, `_xlfn.ANCHORARRAY(A1)` for the spill
//! `A1#` and `_xlfn.SINGLE(A1:A9)` for the implicit intersection `@A1:A9`;
//! where Excel reads a formula without dynamic-array metadata with implicit
//! intersection; table references, which a file spells apart ([`table_references`]);
//! and the check of which formulas an XLSX file marks as
//! dynamic arrays. The conversion works on the lexer's tokens, so it lives
//! beside the lexer, not in the workbook transport.

use sheetwrite_base::{is_in_name, same_local_name, sheet_name_key};

use crate::calc::{parse, parse_a1, Tok};
use crate::eval::{gives_several, Shapes};
use crate::formula_tokens::{lex_tolerant, Spanned};
use crate::sheet_handle::SheetHandle;
use crate::store::names::{Bindings, NameScope, NamesByValues, NamesOnSheet};
use name_uses::{NameUses, OtherNames};
use old_style_reading::LegacyReading;
use prefixes::{
    future_prefix, is_eta_lambda, strip_optional_prefix, strip_prefix, OPTIONAL_PREFIX,
};
use table_references::{
    bare_table_at, row_of_column, table_ref_from_xlsx, table_ref_to_xlsx, FormulaTables,
};
use trim_refs::{trim_ref_from_xlsx, trim_ref_to_xlsx, Respelled};

/// The error of a batch with more sources than a `u32` index counts.
const TOO_MANY_SOURCES: &str = "XLSX formula batch has too many sources";

mod linked_workbooks;
mod name_uses;
mod old_style_reading;
mod prefixes;
mod table_references;
mod trim_refs;

pub(crate) use linked_workbooks::renamed_workbooks;

fn identifier<'a>(token: &'a Spanned<'_>) -> Option<&'a str> {
    match &token.tok {
        Ok(Tok::Ident(name, false)) => Some(name),
        _ => None,
    }
}

fn is_qualified(tokens: &[Spanned<'_>], index: usize) -> bool {
    matches!(
        tokens.get(index + 1).map(|token| &token.tok),
        Some(Ok(Tok::Bang | Tok::Structured(_)))
    ) || index
        .checked_sub(1)
        .is_some_and(|previous| matches!(tokens[previous].tok, Ok(Tok::Bang)))
}

/// The first token of the cell reference at token `cell`, its sheet qualifier
/// (`Sheet1!A1`) included, so the qualifier is copied as written and never
/// read as a function name. `None` when the token is not a cell reference.
fn reference_first(tokens: &[Spanned<'_>], cell: usize) -> Option<usize> {
    parse_a1(identifier(tokens.get(cell)?)?)?;
    if cell >= 2 && matches!(tokens[cell - 1].tok, Ok(Tok::Bang)) {
        return matches!(tokens[cell - 2].tok, Ok(Tok::Ident(_, _))).then_some(cell - 2);
    }
    Some(cell)
}

/// Where the reference that the `#` after `cell` follows starts: the cell,
/// or the written range that ends with it (`A1:Y1#`, which Excel writes as
/// `_xlfn.ANCHORARRAY(A1:Y1)`), with its sheet. The parser reads a chain in
/// pairs: `A1:A2:Y1#` has the anchor Y1, and `A1:A2:X1:Y1#` has X1:Y1.
fn spill_reference_start(tokens: &[Spanned<'_>], cell: usize) -> Option<usize> {
    // The first token of each cell in the chain, from the last one back.
    let mut chain = vec![reference_first(tokens, cell)?];
    while let Some(before) = chain.last().and_then(|first| first.checked_sub(2)) {
        if !matches!(tokens[before + 1].tok, Ok(Tok::Colon | Tok::TrimColon(_))) {
            break;
        }
        let Some(first) = reference_first(tokens, before) else {
            break;
        };
        chain.push(first);
    }

    let mut start = cell;
    let mut open = None;
    for first in chain.into_iter().rev() {
        let range_start = open
            .take()
            .filter(|&from| ends_range_from(tokens, from, first));
        start = range_start.unwrap_or(first);
        open = range_start.is_none().then_some(first);
    }

    tokens.get(start).map(|token| token.start)
}

/// Whether the cell at token `to` ends a range that starts at token `from`: it names no sheet, or
/// the same one.
fn ends_range_from(tokens: &[Spanned<'_>], from: usize, to: usize) -> bool {
    let sheet = |first: usize| {
        let is_sheet = matches!(
            tokens.get(first + 1).map(|next| &next.tok),
            Some(Ok(Tok::Bang))
        );
        match &tokens[first].tok {
            Ok(Tok::Ident(name, _)) if is_sheet => Some(name),
            _ => None,
        }
    };
    let Some(to_sheet) = sheet(to) else {
        return true;
    };
    sheet(from).is_some_and(|from_sheet| sheet_name_key(from_sheet) == sheet_name_key(to_sheet))
}

/// The reference inside an `_xlfn.ANCHORARRAY(...)` call, as byte offsets.
struct AnchorReference {
    /// The reference text.
    reference: std::ops::Range<usize>,
    /// Where the call's closing `)` ends.
    call_end: usize,
}

fn anchor_reference(tokens: &[Spanned<'_>], function: usize) -> Option<AnchorReference> {
    if !matches!(tokens.get(function + 1)?.tok, Ok(Tok::LParen)) {
        return None;
    }
    let argument = function + 2;
    let cell = if matches!(tokens.get(argument + 1)?.tok, Ok(Tok::Bang)) {
        argument + 2
    } else {
        argument
    };
    let start = tokens.get(reference_first(tokens, cell)?)?.start;
    // `_xlfn.ANCHORARRAY(A1:Y1)`, Excel's `A1:Y1#`, ends with a second cell.
    let range_end = matches!(tokens.get(cell + 1)?.tok, Ok(Tok::Colon))
        .then(|| cell + 2)
        .filter(|&last| {
            tokens
                .get(last)
                .and_then(identifier)
                .and_then(parse_a1)
                .is_some()
        });
    let end_index = range_end.unwrap_or(cell);
    let end = tokens.get(end_index)?;
    let close = tokens.get(end_index + 1)?;
    matches!(close.tok, Ok(Tok::RParen)).then_some(AnchorReference {
        reference: start..end.end,
        call_end: close.end,
    })
}

/// Append unchanged source text before a rewritten token, starting the output on the first change.
fn changed_output<'a>(
    result: &'a mut Option<String>,
    source: &str,
    previous: usize,
    start: usize,
) -> &'a mut String {
    let output = result.get_or_insert_with(|| String::with_capacity(source.len()));
    output.push_str(&source[previous..start]);
    output
}

/// One text edit: the bytes from the first offset to the second, replaced by
/// the text.
type Edit<'a> = (usize, usize, &'a str);

/// Adds `edit` to `edits`, which stay in text order; edits do not overlap.
/// An insertion sorts before an edit that starts where it is.
fn add_edit<'a>(edits: &mut Vec<Edit<'a>>, edit: Edit<'a>) {
    let at = edits.partition_point(|&(start, end, _)| (start, end) <= (edit.0, edit.1));
    edits.insert(at, edit);
}

/// `source[from..to]` with `edits`, in text order, applied; the edits lie
/// inside that range. `None` when an edit is not on character boundaries.
fn edited(source: &str, from: usize, to: usize, edits: &[Edit<'_>]) -> Option<String> {
    let mut output = String::with_capacity(to - from);
    let mut previous = from;
    for &(start, end, text) in edits {
        output.push_str(source.get(previous..start)?);
        output.push_str(text);
        previous = end;
    }
    output.push_str(source.get(previous..to)?);
    Some(output)
}

/// Whether `source[from..to]` with `edits` applied can give several values. A part that can't be
/// read may, unless `source` can't be read either, as with too many calls in a row.
fn text_gives_several(
    source: &str,
    (from, to): (usize, usize),
    edits: &[Edit<'_>],
    shapes: Shapes<'_>,
) -> bool {
    let part = edited(source, from, to, edits).and_then(|text| parse(&text).ok());
    part.map_or_else(|| parse(source).is_ok(), |ast| gives_several(&ast, shapes))
}

/// `source` with `edits`, in text order, applied; `None` without edits.
fn replaced(source: &str, edits: &[Edit<'_>]) -> Option<String> {
    if edits.is_empty() {
        return None;
    }
    edited(source, 0, source.len(), edits)
}

/// A formula's tokens and where each bracket closes, for finding operands
/// without a parse.
struct TokenView<'t, 's> {
    tokens: &'t [Spanned<'s>],
    /// For each `(` and `{`, the index of the token that closes it;
    /// `usize::MAX` for every other token and for a bracket left open.
    closes: Vec<usize>,
    /// The most `(` open at one token.
    nesting: usize,
}

impl<'t, 's> TokenView<'t, 's> {
    fn new(tokens: &'t [Spanned<'s>]) -> Self {
        let mut closes = vec![usize::MAX; tokens.len()];
        let mut open = Vec::new();
        let mut nesting = 0;
        for (index, token) in tokens.iter().enumerate() {
            let opens_group = matches!(token.tok, Ok(Tok::LParen));
            if opens_group || matches!(token.tok, Ok(Tok::LBrace)) {
                open.push(index);
                nesting = nesting.max(open.len() * usize::from(opens_group));
                continue;
            }
            // Any other token than a close leaves the nesting unchanged.
            if !matches!(token.tok, Ok(Tok::RParen | Tok::RBrace)) {
                continue;
            }
            if let Some(slot) = open.pop().and_then(|start| closes.get_mut(start)) {
                *slot = index;
            }
        }
        Self {
            tokens,
            closes,
            nesting,
        }
    }

    fn tok(&self, index: usize) -> Option<&Tok<'s>> {
        self.tokens
            .get(index)
            .and_then(|token| token.tok.as_ref().ok())
    }

    fn close(&self, open: usize) -> Option<usize> {
        self.closes
            .get(open)
            .copied()
            .filter(|&close| close != usize::MAX)
    }

    /// The bytes of the tokens from `start` to `end`, exclusive. `None` without a token between
    /// them, as in the first argument of `ROW( ,1)`.
    fn bytes(&self, start: usize, end: usize) -> Option<(usize, usize)> {
        if start >= end {
            return None;
        }

        let first = self.tokens.get(start)?;
        let last = self.tokens.get(end.checked_sub(1)?)?;
        Some((first.start, last.end))
    }

    /// Whether `span` is a number, a text or a cell written as one token.
    fn is_one_value_or_cell(&self, (start, end): TokenSpan) -> bool {
        end == start + 1
            && match self.tok(start) {
                Some(Tok::Num(_) | Tok::Str(_)) => true,
                Some(Tok::Ident(name, false)) => parse_a1(name).is_some(),
                _ => false,
            }
    }

    /// Whether the token at `index` calls `name`: the name, then `(`.
    fn calls(&self, index: usize, name: &str) -> bool {
        matches!(self.tok(index), Some(Tok::Ident(called, false)) if called.eq_ignore_ascii_case(name))
            && matches!(self.tok(index + 1), Some(Tok::LParen))
    }

    /// The name that the token at `index` calls, in upper case: a name
    /// followed by `(`.
    fn called_name(&self, index: usize) -> Option<String> {
        let Some(Tok::Ident(name, false)) = self.tok(index) else {
            return None;
        };
        matches!(self.tok(index + 1), Some(Tok::LParen)).then(|| name.to_ascii_uppercase())
    }

    /// The index after the primary at `start`: a group, an array constant, a
    /// call, text, or a run of reference tokens such as `'Q1'!A1:B2` or
    /// `A1#`, and the ones that the range operator joins to it, as in
    /// `A1:INDEX(B1:B9,3)`. `None` when no primary starts there.
    fn primary_end(&self, start: usize) -> Option<usize> {
        let mut end = self.part_end(start)?;
        while matches!(self.tok(end), Some(Tok::Colon | Tok::TrimColon(_))) {
            end = self.part_end(end + 1)?;
        }
        Some(end)
    }

    /// The index after one operand of the range operator at `start`; see
    /// [`Self::primary_end`].
    fn part_end(&self, start: usize) -> Option<usize> {
        let tok = self.tok(start)?;
        if matches!(tok, Tok::LParen | Tok::LBrace) {
            return Some(self.close(start)? + 1);
        }

        if matches!(tok, Tok::Ident(_, false)) && matches!(self.tok(start + 1), Some(Tok::LParen)) {
            let mut end = self.close(start + 1)? + 1;
            // `LAMBDA(x,x*2)(A1)`
            while matches!(self.tok(end), Some(Tok::LParen)) {
                end = self.close(end)? + 1;
            }
            return Some(end);
        }

        if matches!(tok, Tok::Str(_)) {
            return Some(start + 1);
        }
        if !matches!(
            tok,
            Tok::Num(_) | Tok::Error(_) | Tok::Ident(..) | Tok::Structured(_)
        ) {
            return None;
        }
        let mut end = start + 1;
        while self.continues_reference(end) {
            end += 1;
        }
        Some(end)
    }

    /// Whether the token at `index` continues the reference before it, as
    /// `!`, `#` and the names, numbers and brackets between them do.
    fn continues_reference(&self, index: usize) -> bool {
        match self.tok(index) {
            Some(Tok::Ident(..)) => !matches!(self.tok(index + 1), Some(Tok::LParen)),
            token => matches!(
                token,
                Some(Tok::Bang | Tok::Hash | Tok::Num(_) | Tok::Error(_) | Tok::Structured(_))
            ),
        }
    }

    /// The index after the primary at `start` and the primaries it
    /// intersects with, as in `A1:C3 B2:D4`.
    fn intersection_end(&self, start: usize) -> Option<usize> {
        let mut end = self.primary_end(start)?;
        while matches!(self.tok(end), Some(Tok::Intersect)) {
            end = self.primary_end(end + 1)?;
        }
        Some(end)
    }

    /// The index after the operand at `start`: its signs and `@`, an
    /// intersection of primaries, then its `%` signs.
    fn operand_end(&self, start: usize) -> Option<usize> {
        let mut end = start;
        while matches!(self.tok(end), Some(Tok::Op('+' | '-' | '@'))) {
            end += 1;
        }
        end = self.intersection_end(end)?;
        while matches!(self.tok(end), Some(Tok::Op('%'))) {
            end += 1;
        }
        Some(end)
    }

    /// What a `LAMBDA` that closes at token `close` is called with, as in `LAMBDA(x,x*2)(A1)`.
    fn direct_call(&self, close: usize) -> Option<Vec<TokenSpan>> {
        if !matches!(self.tok(close + 1), Some(Tok::LParen)) {
            return None;
        }
        self.arguments(close + 2, self.close(close + 1)?)
    }

    /// The arguments from `start` to the call's closing `close`, each up to
    /// the `,` or `)` after it; none for `F()`.
    fn arguments(&self, start: usize, close: usize) -> Option<Vec<TokenSpan>> {
        let mut arguments = Vec::new();
        if start == close {
            return Some(arguments);
        }
        let mut first = start;
        let mut at = start;
        while at < close {
            let tok = self.tok(at)?;
            if matches!(tok, Tok::LParen | Tok::LBrace) {
                at = self.close(at)?;
            } else if matches!(tok, Tok::Comma) {
                arguments.push((first, at));
                first = at + 1;
            }
            at += 1;
        }
        arguments.push((first, close));
        Some(arguments)
    }
}

/// The tokens from the first index to the second, exclusive.
type TokenSpan = (usize, usize);

/// `_xlfn.SINGLE(A1:A9)` as `@A1:A9`; an operand that `@` would not take
/// whole keeps its parentheses, as in `@(A1:C3 B2:D4)`. `None` when the
/// formula calls no `_xlfn.SINGLE`.
fn changed_singles_from_xlsx(source: &str) -> Option<String> {
    const SINGLE: &str = "_xlfn.SINGLE";

    if !source
        .as_bytes()
        .windows(SINGLE.len())
        .any(|window| window.eq_ignore_ascii_case(SINGLE.as_bytes()))
    {
        return None;
    }
    let tokens = lex_tolerant(source);
    let view = TokenView::new(&tokens);
    let mut edits = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        if !view.calls(index, SINGLE) || is_qualified(&tokens, index) {
            continue;
        }
        let (Some(open), Some(close)) = (tokens.get(index + 1), view.close(index + 1)) else {
            continue;
        };
        let bare = view.primary_end(index + 2) == Some(close);
        add_edit(
            &mut edits,
            (token.start, open.end, if bare { "@" } else { "@(" }),
        );
        if let Some(closing) = tokens.get(close).filter(|_| bare) {
            add_edit(&mut edits, (closing.start, closing.end, ""));
        }
    }
    replaced(source, &edits)
}

/// Read XLSX spelling as Excel shows it: without the `_xlfn.`, `_xlws.` and
/// `_xlpm.` prefixes, `_xlfn.ANCHORARRAY(A1)` as `A1#` and
/// `_xlfn.SINGLE(A1:A9)` as `@A1:A9`. `None` when nothing changes.
fn changed_formula_from_xlsx(source: &str, tables: &FormulaTables<'_>) -> Option<String> {
    let spelled = spelled_from_xlsx(source, tables);
    let text = spelled.as_deref().unwrap_or(source);
    let edits = bare_tables(&lex_tolerant(text));
    replaced(text, &edits).or(spelled)
}

/// [`changed_formula_from_xlsx`], with `Sales[]` left for a whole table.
fn spelled_from_xlsx(source: &str, tables: &FormulaTables<'_>) -> Option<String> {
    let singles = changed_singles_from_xlsx(source);
    let text = singles.as_deref().unwrap_or(source);
    changed_names_from_xlsx(text, tables).or(singles)
}

/// Takes the `[]` off whole tables. Where a variable has the table's name, it stays: the name
/// alone would mean the variable.
fn bare_tables(tokens: &[Spanned<'_>]) -> Vec<Edit<'static>> {
    let mut locals = None;
    let mut is_variable = |index: usize| {
        identifier(&tokens[index]).is_some_and(|name| {
            is_local(locals.get_or_insert_with(|| bindings(tokens)), index, name)
        })
    };

    (0..tokens.len())
        .filter_map(|index| bare_table_at(tokens, index).filter(|_| !is_variable(index)))
        .map(|(start, end)| (start, end, ""))
        .collect()
}

/// Read an old-style formula, one without dynamic-array metadata, with `@`
/// where Excel's legacy evaluation intersects: `=A1:A10` reads as
/// `=@A1:A10`. `None` when nothing changes.
fn changed_formula_from_legacy_xlsx(
    source: &str,
    tables: &FormulaTables<'_>,
    shapes: Shapes<'_>,
) -> Option<String> {
    let spelled = spelled_from_xlsx(source, tables);
    let text = spelled.as_deref().unwrap_or(source);
    intersected(text, shapes, OtherNames::One).or(spelled)
}

/// `text`, an old-style formula in the editor's spelling, with its `@` and without the `[]` after
/// a whole table. `None` when nothing changes.
fn intersected(text: &str, shapes: Shapes<'_>, names: OtherNames<'_>) -> Option<String> {
    let tokens = lex_tolerant(text);
    let view = TokenView::new(&tokens);
    let mut edits = bare_tables(&tokens);
    let uses = NameUses::find(text, &view, shapes, names);
    if let Some(reading) = LegacyReading::of(&view, text, shapes, &uses) {
        for edit in reading.insertions(0, text.len()) {
            add_edit(&mut edits, edit);
        }
    }
    replaced(text, &edits)
}

/// An old-style formula with `Sales[@h]` for `@Sales[h]`, as Excel 16.0.20625 shows it for a table
/// of several data rows. With one data row it keeps the `@` in front, and the two differ:
/// `@Sales[h]` is that row's value everywhere, `Sales[@h]` only beside the row. `None` when nothing
/// changes. `has_several_rows` gets a table's name, or `None` for the one that holds the formula.
pub(crate) fn with_rows_of_columns(
    source: &str,
    has_several_rows: impl Fn(Option<&str>) -> bool,
) -> Option<String> {
    if !source.contains('@') || !source.contains('[') {
        return None;
    }

    let tokens = lex_tolerant(source);
    let view = TokenView::new(&tokens);
    let rows: Vec<_> = (0..tokens.len())
        .filter(|&index| matches!(view.tok(index), Some(Tok::Op('@'))))
        .filter_map(|index| {
            let end = view.intersection_end(index + 1)?;
            let operand = view.bytes(index + 1, end)?;
            let row = row_of_column(source, &tokens, operand, &has_several_rows)?;
            Some((tokens[index].start, row))
        })
        .collect();

    let edits: Vec<_> = rows
        .iter()
        .map(|(at, row)| (*at, row.end, row.text.as_str()))
        .collect();
    replaced(source, &edits)
}

fn changed_names_from_xlsx(source: &str, tables: &FormulaTables<'_>) -> Option<String> {
    let tokens = lex_tolerant(source);
    let mut result = None;
    let mut previous = 0;
    for (index, token) in tokens.iter().enumerate() {
        if token.start < previous {
            continue;
        }
        if let Some(Respelled { start, end, text }) =
            table_ref_from_xlsx(source, &tokens, index, tables)
        {
            changed_output(&mut result, source, previous, start).push_str(&text);
            previous = end;
            continue;
        }
        let Some(name) = identifier(token) else {
            continue;
        };
        if is_qualified(&tokens, index) {
            continue;
        }
        if name.eq_ignore_ascii_case("_xlfn.ANCHORARRAY") {
            if let Some(anchor) = anchor_reference(&tokens, index) {
                let output = changed_output(&mut result, source, previous, token.start);
                output.push_str(&source[anchor.reference]);
                output.push('#');
                previous = anchor.call_end;
                continue;
            }
        }
        if let Some(Respelled { start, end, text }) = trim_ref_from_xlsx(source, &tokens, index) {
            changed_output(&mut result, source, previous, start).push_str(&text);
            previous = end;
            continue;
        }
        if let Some(optional) = strip_optional_prefix(name) {
            let output = changed_output(&mut result, source, previous, token.start);
            output.push('[');
            output.push_str(optional);
            output.push(']');
            previous = token.end;
            continue;
        }
        let bare = strip_prefix(name);
        if bare.len() == name.len() {
            continue;
        }
        let output = changed_output(&mut result, source, previous, token.start);
        output.push_str(bare);
        previous = token.end;
    }
    result.map(|mut output| {
        output.push_str(&source[previous..]);
        output
    })
}

struct Binding<'a> {
    name: &'a str,
    declaration: usize,
    start: usize,
    end: usize,
    given: Given,
}

/// Where a name of a `LET` or `LAMBDA` gets its value.
#[derive(Clone, Copy)]
enum Given {
    /// The argument after a name of a `LET`.
    Value(TokenSpan),
    /// Whatever the `LAMBDA` is called with.
    Parameter,
}

impl Binding<'_> {
    /// Whether the token at `index` can use the name.
    fn covers(&self, index: usize) -> bool {
        (self.start..self.end).contains(&index)
    }
}

struct Frame {
    start: usize,
    arguments: Vec<(usize, usize)>,
    argument_start: usize,
}

/// Pushes to `bindings` the names that a `LAMBDA` (when `lambda`) or `LET`
/// call, which ends at token `end`, declares with its `arguments`: each
/// parameter, or each name of a `LET` pair, as one token. A name is in
/// scope from the next argument after its value (the body, for a
/// `LAMBDA`) to the end of the call.
fn push_bindings<'a>(
    bindings: &mut Vec<Binding<'a>>,
    tokens: &'a [Spanned<'_>],
    arguments: &[(usize, usize)],
    lambda: bool,
    end: usize,
) {
    let Some(body) = arguments.last() else {
        return;
    };
    for (position, &(start, stop)) in arguments.iter().enumerate().take(arguments.len() - 1) {
        if (!lambda && position % 2 != 0) || stop != start + 1 {
            continue;
        }
        let optional = lambda.then(|| optional_parameter(&tokens[start])).flatten();
        let Some(parameter) = identifier(&tokens[start]).or(optional) else {
            continue;
        };
        let scope_start = if lambda {
            body.0
        } else {
            arguments
                .get(position + 2)
                .map_or(end, |argument| argument.0)
        };
        let given = if lambda {
            Given::Parameter
        } else {
            Given::Value(arguments[position + 1])
        };

        bindings.push(Binding {
            name: strip_prefix(parameter),
            declaration: start,
            start: scope_start,
            end,
            given,
        });
    }
}

fn bindings<'a>(tokens: &'a [Spanned<'_>]) -> Vec<Binding<'a>> {
    if !tokens.iter().any(|token| {
        identifier(token).is_some_and(|name| {
            let bare = strip_prefix(name);
            bare.eq_ignore_ascii_case("LAMBDA") || bare.eq_ignore_ascii_case("LET")
        })
    }) {
        return Vec::new();
    }
    let mut frames: Vec<Frame> = Vec::new();
    let mut bindings = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        match token.tok {
            Ok(Tok::LParen | Tok::LBrace) => frames.push(Frame {
                start: index,
                arguments: Vec::new(),
                argument_start: index + 1,
            }),
            Ok(Tok::Comma | Tok::Semicolon) => {
                if let Some(frame) = frames.last_mut() {
                    frame.arguments.push((frame.argument_start, index));
                    frame.argument_start = index + 1;
                }
            }
            Ok(Tok::RParen | Tok::RBrace) => {
                let Some(mut frame) = frames.pop() else {
                    continue;
                };
                frame.arguments.push((frame.argument_start, index));
                let Some(name) = frame
                    .start
                    .checked_sub(1)
                    .and_then(|index| identifier(&tokens[index]))
                else {
                    continue;
                };
                let bare_name = strip_prefix(name);
                let lambda = bare_name.eq_ignore_ascii_case("LAMBDA");
                if !lambda && !bare_name.eq_ignore_ascii_case("LET") {
                    continue;
                }
                push_bindings(&mut bindings, tokens, &frame.arguments, lambda, index);
            }
            _ => {}
        }
    }
    bindings
}

/// The name of a LAMBDA parameter in brackets, `[b]`, which a call can leave
/// out.
fn optional_parameter<'a>(token: &'a Spanned<'_>) -> Option<&'a str> {
    let Ok(Tok::Structured(text)) = &token.tok else {
        return None;
    };
    let name = text.strip_prefix('[')?.strip_suffix(']')?.trim();
    name.chars()
        .all(|character| character == '_' || is_in_name(character))
        .then_some(name)
}

/// Whether token `index` is the LET or LAMBDA name `name`.
fn is_local(bindings: &[Binding<'_>], index: usize, name: &str) -> bool {
    bindings.iter().any(|binding| {
        same_local_name(binding.name, name)
            && (binding.declaration == index || binding.covers(index))
    })
}

/// Write each `@` of a formula as Excel stores it. A formula that is no
/// dynamic array is read with legacy evaluation, so an `@` that legacy
/// evaluation applies anyway is left out, and Excel and a legacy import show
/// it again; every other `@` is `_xlfn.SINGLE(...)`, as Excel writes a mixed
/// formula
/// ([implicit intersection
/// operator](https://support.microsoft.com/en-us/office/implicit-intersection-operator-ce3be07b-0101-4450-a24e-c1c999be2b34)).
fn changed_singles_in(
    source: &str,
    view: &TokenView<'_, '_>,
    reading: &FileReading,
) -> Option<String> {
    if !source.contains('@') {
        return None;
    }
    let old_style = match reading {
        FileReading::OldStyle(read) => read.as_ref(),
        FileReading::Dynamic => None,
    };
    let mut edits = Vec::new();
    for (index, token) in view.tokens.iter().enumerate() {
        if !matches!(token.tok, Ok(Tok::Op('@'))) {
            continue;
        }
        let Some(end) = view.intersection_end(index + 1) else {
            continue;
        };
        let grouped = matches!(view.tok(index + 1), Some(Tok::LParen))
            && view.primary_end(index + 1) == Some(end);
        if old_style.is_some_and(|read| read.restores(token.start)) {
            add_edit(&mut edits, (token.start, token.end, ""));
        } else if grouped {
            add_edit(&mut edits, (token.start, token.end, "_xlfn.SINGLE"));
        } else if let Some((_, operand_end)) = view.bytes(index + 1, end) {
            add_edit(&mut edits, (token.start, token.end, "_xlfn.SINGLE("));
            add_edit(&mut edits, (operand_end, operand_end, ")"));
        }
    }
    replaced(source, &edits)
}

/// Write a formula as Excel stores it. This is lexical: unknown functions and
/// incomplete formulas keep their text, which a parse would refuse.
fn changed_formula_to_xlsx(
    source: &str,
    tables: &FormulaTables<'_>,
    shapes: Shapes<'_>,
) -> Option<String> {
    export_formula(source, tables, FormulaCell::outside_workbook(shapes)).0
}

fn changed_names_in(
    source: &str,
    tokens: &[Spanned<'_>],
    tables: &FormulaTables<'_>,
) -> Option<String> {
    let bindings = bindings(tokens);
    let mut result = None;
    let mut previous = 0;
    for (index, token) in tokens.iter().enumerate() {
        if token.start < previous {
            continue;
        }
        if let Some(name) = optional_parameter(token)
            .filter(|_| bindings.iter().any(|binding| binding.declaration == index))
        {
            let output = changed_output(&mut result, source, previous, token.start);
            output.push_str(OPTIONAL_PREFIX);
            output.push_str(name);
            previous = token.end;
            continue;
        }
        // A reference that the last change already took a part of stays as written.
        let reference = trim_ref_to_xlsx(source, tokens, index + 1)
            .or_else(|| table_ref_to_xlsx(source, tokens, index, tables))
            .filter(|reference| reference.start >= previous);
        if let Some(Respelled { start, end, text }) = reference {
            changed_output(&mut result, source, previous, start).push_str(&text);
            previous = end;
            continue;
        }
        if matches!(
            tokens.get(index + 1).map(|token| &token.tok),
            Some(Ok(Tok::Hash))
        ) {
            let anchor = spill_reference_start(tokens, index).filter(|&start| start >= previous);
            if let Some(start) = anchor {
                let output = changed_output(&mut result, source, previous, start);
                output.push_str("_xlfn.ANCHORARRAY(");
                output.push_str(&source[start..token.end]);
                output.push(')');
                previous = tokens[index + 1].end;
                continue;
            }
        }
        let Some(name) = identifier(token) else {
            continue;
        };
        if is_qualified(tokens, index) {
            continue;
        }
        let bare = strip_prefix(name);
        let bound = is_local(&bindings, index, bare);
        let calls = !bound
            && matches!(
                tokens.get(index + 1).map(|token| &token.tok),
                Some(Ok(Tok::LParen))
            );
        let prefix = if bound {
            "_xlpm."
        } else if calls {
            future_prefix(bare)
        } else if is_eta_lambda(tokens, index, bare) {
            "_xleta."
        } else {
            ""
        };
        if prefix.is_empty() || name.starts_with(prefix) || strip_optional_prefix(name).is_some() {
            continue;
        }
        let output = changed_output(&mut result, source, previous, token.start);
        output.push_str(prefix);
        output.push_str(bare);
        previous = token.end;
    }
    result.map(|mut output| {
        output.push_str(&source[previous..]);
        output
    })
}

/// One slice of joined sources, located by cumulative JavaScript string lengths.
/// ASCII batches use byte offsets directly; other batches walk each UTF-8 character once.
fn batch_source<'a>(
    joined: &'a str,
    previous: &mut (usize, usize),
    end: u32,
    ascii: bool,
) -> Result<&'a str, &'static str> {
    let end_utf16 = end as usize;
    let (start_byte, start_utf16) = *previous;
    if end_utf16 < start_utf16 {
        return Err("XLSX formula ends must be nondecreasing");
    }
    let end_byte = if ascii {
        end_utf16
    } else {
        let mut units = start_utf16;
        let mut bytes = start_byte;
        for character in joined[start_byte..].chars() {
            if units == end_utf16 {
                break;
            }
            units += character.len_utf16();
            bytes += character.len_utf8();
            if units > end_utf16 {
                return Err("XLSX formula end splits a surrogate pair");
            }
        }
        if units != end_utf16 {
            return Err("XLSX formula end is outside the joined source");
        }
        bytes
    };
    let source = joined
        .get(start_byte..end_byte)
        .ok_or("XLSX formula end is outside the joined source")?;
    *previous = (end_byte, end_utf16);
    Ok(source)
}

/// Which way a batch converts its formulas.
#[derive(Clone, Copy)]
enum Conversion {
    /// Editor spelling to XLSX spelling.
    Export,
    /// XLSX spelling to editor spelling, for formulas that Excel marks as
    /// dynamic arrays and defined names.
    Import,
    /// XLSX spelling to editor spelling, for cell formulas without
    /// dynamic-array metadata, which Excel reads with implicit intersection.
    ImportLegacy,
}

/// Runs `read` with the shapes of formulas outside any workbook, where a name stands for nothing.
fn without_workbook<R>(read: impl FnOnce(Shapes<'_>) -> R) -> R {
    let bindings = Bindings::default();
    let scope = NameScope::new(&bindings, SheetHandle::from_raw(0));
    read(Shapes::top(scope))
}

/// The changed formulas of a joined batch; their input indices go to the front of `changed_indices`.
fn changed_formula_batch(
    joined: &str,
    ends: &[u32],
    conversion: Conversion,
    tables: &FormulaTables<'_>,
    changed_indices: &mut [u32],
) -> Result<Vec<String>, &'static str> {
    if changed_indices.len() < ends.len() {
        return Err("XLSX changed formula indices are shorter than the batch");
    }
    without_workbook(|shapes| {
        let ascii = joined.is_ascii();
        let mut previous = (0, 0);
        let mut formulas = Vec::new();
        for (index, &end) in ends.iter().enumerate() {
            let source = batch_source(joined, &mut previous, end, ascii)?;
            let changed = match conversion {
                Conversion::Export => changed_formula_to_xlsx(source, tables, shapes),
                Conversion::Import => changed_formula_from_xlsx(source, tables),
                Conversion::ImportLegacy => {
                    changed_formula_from_legacy_xlsx(source, tables, shapes)
                }
            };
            let Some(converted) = changed else {
                continue;
            };
            let Some(slot) = changed_indices.get_mut(formulas.len()) else {
                return Err("XLSX changed formula indices are shorter than the batch");
            };
            *slot = u32::try_from(index).map_err(|_| TOO_MANY_SOURCES)?;
            formulas.push(converted);
        }
        if previous.0 != joined.len() {
            return Err("XLSX formula ends do not cover the joined source");
        }
        Ok(formulas)
    })
}

#[expect(
    clippy::fn_params_excessive_bools,
    reason = "takes its JavaScript export's flat arguments"
)]
pub fn convert_xlsx_formulas(
    joined: &str,
    ends: &[u32],
    exporting: bool,
    legacy: bool,
    table_names: &[String],
    table: &str,
    changed_indices: &mut [u32],
) -> Result<Vec<String>, &'static str> {
    let conversion = if exporting {
        Conversion::Export
    } else if legacy {
        Conversion::ImportLegacy
    } else {
        Conversion::Import
    };
    let tables = FormulaTables::new(table_names, table);
    changed_formula_batch(joined, ends, conversion, &tables, changed_indices)
}

/// How Excel reads a formula of a file whose operand gives several values where one is expected.
#[derive(Clone, Copy, Debug)]
pub enum SeveralValues {
    /// As an array, so that the formula can fill several cells.
    Array,
    /// It takes the value in the formula's own row or column, as Excel did before dynamic arrays.
    Intersection,
}

/// The formula of a file in the editor's spelling, or `None` when it is spelled the same.
#[must_use]
pub fn typed_formula(source: &str, several: SeveralValues) -> Option<String> {
    match several {
        SeveralValues::Array => formula_from_file(source, ""),
        SeveralValues::Intersection => without_workbook(|shapes| {
            changed_formula_from_legacy_xlsx(source, &FormulaTables::default(), shapes)
        }),
    }
}

/// The formula in the spelling of a file, or `None` when it is spelled the same, and whether Excel
/// must read it as a dynamic array.
#[must_use]
pub fn formula_for_file(source: &str) -> (Option<String>, bool) {
    without_workbook(|shapes| {
        let cell = FormulaCell::outside_workbook(shapes);
        export_formula(source, &FormulaTables::default(), cell)
    })
}

/// The formula of a file with the array mark as Excel shows it, or `None` when it is spelled the
/// same. `table` is the name of the table that its cell is in, which Excel leaves out, or empty.
pub(crate) fn formula_from_file(source: &str, table: &str) -> Option<String> {
    changed_formula_from_xlsx(source, &FormulaTables::new(&[], table))
}

/// The formula of a file without the array mark, in the editor's spelling but still without the
/// `@` that Excel shows: [`with_intersections`] adds them once the names of the workbook are known.
pub(crate) fn old_formula_from_file(source: &str, table: &str) -> Option<String> {
    spelled_from_xlsx(source, &FormulaTables::new(&[], table))
}

/// A formula from [`old_formula_from_file`] with `@` where Excel takes one of several values.
/// `None` when nothing changes.
pub(crate) fn with_intersections(source: &str, names: NamesOnSheet<'_>) -> Option<String> {
    without_workbook(|shapes| intersected(source, shapes, OtherNames::Of(names)))
}

/// What the export knows about the cell of a formula.
#[derive(Clone, Copy)]
struct FormulaCell<'a> {
    shapes: Shapes<'a>,
    names: OtherNames<'a>,
    /// Whether the result fills more cells, or would with room for it.
    fills_area: bool,
}

impl<'a> FormulaCell<'a> {
    const fn outside_workbook(shapes: Shapes<'a>) -> Self {
        Self {
            shapes,
            names: OtherNames::Unknown,
            fills_area: false,
        }
    }
}

/// How Excel must read a formula in a file.
enum FileReading {
    /// As a dynamic array, with the array mark.
    Dynamic,
    /// Without the mark. The old-style reading is the one that an import makes of the file, and
    /// `None` for a formula that can't be read.
    OldStyle(Option<LegacyReading>),
}

impl FileReading {
    /// A formula needs the mark when its result fills an area, or when the
    /// old-style reading would intersect an operand that has no `@`, such as
    /// the result of `=SEQUENCE(3)` or the ranges of `=SUM(A1:A3*B1:B3)`. So
    /// does one that the reading does not follow.
    fn of(source: &str, view: &TokenView<'_, '_>, cell: FormulaCell<'_>) -> Self {
        if cell.fills_area {
            return Self::Dynamic;
        }

        let read = |names| {
            let uses = NameUses::find(source, view, cell.shapes, names);
            LegacyReading::of(view, source, cell.shapes, &uses)
        };
        match read(cell.names) {
            Some(reading) if reading.is_dynamic() => Self::Dynamic,
            // The import of a text alone puts no `@` before a name that it doesn't know.
            Some(_) if matches!(cell.names, OtherNames::Unknown) => {
                Self::OldStyle(read(OtherNames::One))
            }
            Some(reading) => Self::OldStyle(Some(reading)),
            // One that parses can still give several values.
            None if parse(source).is_ok() => Self::Dynamic,
            None => Self::OldStyle(None),
        }
    }

    const fn is_dynamic(&self) -> bool {
        matches!(self, Self::Dynamic)
    }
}

/// Whether Excel must read `source`, a formula outside any workbook, as a dynamic array.
fn is_dynamic_array(source: &str, shapes: Shapes<'_>) -> bool {
    let tokens = lex_tolerant(source);
    let cell = FormulaCell::outside_workbook(shapes);
    FileReading::of(source, &TokenView::new(&tokens), cell).is_dynamic()
}

/// The XLSX spelling of a formula when it changes, and whether Excel must read
/// the formula as a dynamic array.
fn export_formula(
    source: &str,
    tables: &FormulaTables<'_>,
    cell: FormulaCell<'_>,
) -> (Option<String>, bool) {
    let tokens = lex_tolerant(source);
    tables.bracketed(source, &tokens).map_or_else(
        || export_tokens(source, &tokens, tables, cell),
        |bracketed| {
            let (changed, dynamic) =
                export_tokens(&bracketed, &lex_tolerant(&bracketed), tables, cell);
            (changed.or(Some(bracketed)), dynamic)
        },
    )
}

/// The functions that fetch something from outside the workbook.
const LIVE_DATA_FUNCTIONS: [&str; 8] = [
    "DDE",
    "RTD",
    "WEBSERVICE",
    "CUBEMEMBER",
    "CUBEVALUE",
    "CUBESET",
    "CUBESETCOUNT",
    "CUBERANKEDMEMBER",
];

/// Whether `source` calls a function that fetches something from outside the
/// workbook, such as `RTD`.
pub(crate) fn reads_live_data(source: &str) -> bool {
    let upper = source.to_ascii_uppercase();
    if !["DDE", "RTD", "WEBSERVICE", "CUBE"]
        .iter()
        .any(|part| upper.contains(part))
    {
        return false;
    }

    let tokens = lex_tolerant(source);
    let view = TokenView::new(&tokens);
    (0..tokens.len()).any(|index| {
        view.called_name(index)
            .is_some_and(|name| LIVE_DATA_FUNCTIONS.contains(&strip_prefix(&name)))
    })
}

/// Spells formulas for a file, one at a time.
pub(crate) struct FileSpelling {
    tables: FormulaTables<'static>,
    names: NamesByValues,
    /// Empty, because `names` says what the names of the workbook stand for.
    bindings: Bindings,
}

/// Where a formula is that a file gets.
pub(crate) struct FormulaPlace<'a> {
    pub(crate) sheet: SheetHandle,
    /// The name of the table that holds the cell.
    pub(crate) table: Option<&'a str>,
    /// Whether the result fills more cells, or would with room for it.
    pub(crate) fills_area: bool,
}

/// A formula as a file holds it.
pub(crate) struct FileFormulaText {
    /// Without `=`.
    pub(crate) text: String,
    /// Whether Excel must read it as a dynamic array.
    pub(crate) is_dynamic: bool,
}

impl FileSpelling {
    pub(crate) fn new(table_names: &[String], names: NamesByValues) -> Self {
        Self {
            tables: FormulaTables::new(table_names, ""),
            names,
            bindings: Bindings::default(),
        }
    }

    pub(crate) fn spell(&self, source: &str, place: &FormulaPlace<'_>) -> FileFormulaText {
        let cell = FormulaCell {
            shapes: Shapes::top(NameScope::new(&self.bindings, place.sheet)),
            names: OtherNames::Of(self.names.on_sheet(place.sheet)),
            fills_area: place.fills_area,
        };
        let tables = self.tables.inside(place.table);
        let (changed, is_dynamic) = export_formula(source, &tables, cell);
        let mut text = changed.unwrap_or_else(|| source.to_owned());
        if text.starts_with('=') {
            text.remove(0);
        }

        FileFormulaText { text, is_dynamic }
    }
}

/// [`export_formula`] of a text already lexed into `tokens`.
fn export_tokens(
    source: &str,
    tokens: &[Spanned<'_>],
    tables: &FormulaTables<'_>,
    cell: FormulaCell<'_>,
) -> (Option<String>, bool) {
    let view = TokenView::new(tokens);
    let reading = FileReading::of(source, &view, cell);
    let changed = match changed_singles_in(source, &view, &reading) {
        // The `@` spellings changed the text, so its names are found in the new text.
        Some(singles) => {
            changed_names_in(&singles, &lex_tolerant(&singles), tables).or(Some(singles))
        }
        None => changed_names_in(source, tokens, tables),
    };
    (changed, reading.is_dynamic())
}

/// The changed XLSX spellings of a joined editor-spelling batch, with their
/// input indices at the front of `changed_indices`, as
/// [`changed_formula_batch`] writes an export; and 1 in `dynamic_arrays` for
/// each formula [`array_formula_batch`] lists, 0 for the others.
fn export_formula_batch(
    joined: &str,
    ends: &[u32],
    tables: &FormulaTables<'_>,
    changed_indices: &mut [u32],
    dynamic_arrays: &mut [u8],
) -> Result<Vec<String>, &'static str> {
    if changed_indices.len() < ends.len() || dynamic_arrays.len() < ends.len() {
        return Err("XLSX export formula buffers are shorter than the batch");
    }
    without_workbook(|shapes| {
        let ascii = joined.is_ascii();
        let mut previous = (0, 0);
        let mut formulas = Vec::new();
        for ((index, &end), dynamic_slot) in ends.iter().enumerate().zip(dynamic_arrays.iter_mut())
        {
            let source = batch_source(joined, &mut previous, end, ascii)?;
            let cell = FormulaCell::outside_workbook(shapes);
            let (changed, dynamic) = export_formula(source, tables, cell);
            *dynamic_slot = u8::from(dynamic);
            let Some(converted) = changed else {
                continue;
            };
            let Some(slot) = changed_indices.get_mut(formulas.len()) else {
                return Err("XLSX export formula buffers are shorter than the batch");
            };
            *slot = u32::try_from(index).map_err(|_| TOO_MANY_SOURCES)?;
            formulas.push(converted);
        }
        if previous.0 != joined.len() {
            return Err("XLSX formula ends do not cover the joined source");
        }
        Ok(formulas)
    })
}

/// The input indices of the batch's sources that Excel must read as dynamic
/// arrays, in order. With no workbook a name stands for nothing.
fn array_formula_batch(joined: &str, ends: &[u32]) -> Result<Vec<u32>, &'static str> {
    let ascii = joined.is_ascii();
    without_workbook(|shapes| {
        let mut previous = (0, 0);
        let mut arrays = Vec::new();
        for (index, &end) in ends.iter().enumerate() {
            let source = batch_source(joined, &mut previous, end, ascii)?;
            if is_dynamic_array(source, shapes) {
                arrays.push(u32::try_from(index).map_err(|_| TOO_MANY_SOURCES)?);
            }
        }
        if previous.0 != joined.len() {
            return Err("XLSX formula ends do not cover the joined source");
        }
        Ok(arrays)
    })
}

pub fn xlsx_array_formulas(joined: &str, ends: &[u32]) -> Result<Vec<u32>, &'static str> {
    array_formula_batch(joined, ends)
}

pub fn export_xlsx_formulas(
    joined: &str,
    ends: &[u32],
    table_names: &[String],
    table: &str,
    changed_indices: &mut [u32],
    dynamic_arrays: &mut [u8],
) -> Result<Vec<String>, &'static str> {
    let tables = FormulaTables::new(table_names, table);
    export_formula_batch(joined, ends, &tables, changed_indices, dynamic_arrays)
}

#[cfg(test)]
mod tests {
    use super::{
        array_formula_batch, changed_formula_batch, changed_formula_from_legacy_xlsx,
        changed_formula_from_xlsx, changed_formula_to_xlsx, export_formula_batch, is_dynamic_array,
        without_workbook, Conversion, FormulaTables,
    };
    use crate::calc::{read_brackets, TableSpelling};

    fn formula_from_xlsx(source: &str) -> String {
        changed_formula_from_xlsx(source, &FormulaTables::default())
            .unwrap_or_else(|| source.to_owned())
    }

    fn formula_to_xlsx(source: &str) -> String {
        without_workbook(|shapes| {
            changed_formula_to_xlsx(source, &FormulaTables::default(), shapes)
        })
        .unwrap_or_else(|| source.to_owned())
    }

    #[test]
    fn future_functions_and_bindings_keep_lexical_scopes() {
        let cases = [
            ("=LET(x,1,x+1)", "=_xlfn.LET(_xlpm.x,1,_xlpm.x+1)"),
            ("=let(x,1,X+1)", "=_xlfn.let(_xlpm.x,1,_xlpm.X+1)"),
            ("=LET(x,x+1,x)+x", "=_xlfn.LET(_xlpm.x,x+1,_xlpm.x)+x"),
            (
                "=LET(x,1,LET(x,x+1,x))+x",
                "=_xlfn.LET(_xlpm.x,1,_xlfn.LET(_xlpm.x,_xlpm.x+1,_xlpm.x))+x",
            ),
            (
                "=LAMBDA(value,value+1)",
                "=_xlfn.LAMBDA(_xlpm.value,_xlpm.value+1)",
            ),
            (
                "=LAMBDA(value,LAMBDA(other,value+other))",
                "=_xlfn.LAMBDA(_xlpm.value,_xlfn.LAMBDA(_xlpm.other,_xlpm.value+_xlpm.other))",
            ),
            (
                "=LAMBDA(value,LET(value,2,value))+value",
                "=_xlfn.LAMBDA(_xlpm.value,_xlfn.LET(_xlpm.value,2,_xlpm.value))+value",
            ),
            ("=LAMBDA(fn,fn(2))", "=_xlfn.LAMBDA(_xlpm.fn,_xlpm.fn(2))"),
            (
                "=LAMBDA(a,[b],IF(ISOMITTED(b),a,a+b))(1)",
                "=_xlfn.LAMBDA(_xlpm.a,_xlop.b,IF(_xlfn.ISOMITTED(_xlpm.b),_xlpm.a,_xlpm.a+_xlpm.b))(1)",
            ),
            // These names differ, though `=` calls their texts equal.
            (
                "=LET(Maße,1,MASSE+Maße)",
                "=_xlfn.LET(_xlpm.Maße,1,MASSE+_xlpm.Maße)",
            ),
            (
                "=LAMBDA(a,[e\u{301}],e\u{301}+a)",
                "=_xlfn.LAMBDA(_xlpm.a,_xlop.e\u{301},_xlpm.e\u{301}+_xlpm.a)",
            ),
            (
                "=SUM(A1)+FILTER(A1:A3,A1:A3>0)",
                "=SUM(A1)+_xlfn._xlws.FILTER(A1:A3,A1:A3>0)",
            ),
            ("=sort(A1:A3)", "=_xlfn._xlws.sort(A1:A3)"),
            (
                "=IFNA(XLOOKUP(1,A1:A3,B1:B3),0)",
                "=_xlfn.IFNA(_xlfn.XLOOKUP(1,A1:A3,B1:B3),0)",
            ),
            (
                "=ifna(xlookup(1,A1:A3,B1:B3),0)",
                "=_xlfn.ifna(_xlfn.xlookup(1,A1:A3,B1:B3),0)",
            ),
            (
                "=LAMBDA(value,\"_xlpm.value\"&'value'!A1&Table[value])",
                "=_xlfn.LAMBDA(_xlpm.value,\"_xlpm.value\"&'value'!A1&Table[value])",
            ),
            ("=SUM(@A1:A10)", "=SUM(_xlfn.SINGLE(A1:A10))"),
            (
                "=COUNT(@A1#)",
                "=COUNT(_xlfn.SINGLE(_xlfn.ANCHORARRAY(A1)))",
            ),
            ("=SUM(@(A1:C3 B2:D4))", "=SUM(_xlfn.SINGLE(A1:C3 B2:D4))"),
            // A mixed formula is a dynamic array, so its `@` stays.
            (
                "=A1:A10+@INDEX(A1:B10,0,1)",
                "=A1:A10+_xlfn.SINGLE(INDEX(A1:B10,0,1))",
            ),
            // A legacy import cannot tell a name of several cells, so it
            // would not put this `@` back.
            ("=@Data+1", "=_xlfn.SINGLE(Data)+1"),
        ];
        for (plain, xlsx) in cases {
            assert_eq!(formula_to_xlsx(plain), xlsx);
            assert_eq!(formula_to_xlsx(xlsx), xlsx);
            assert_eq!(formula_from_xlsx(xlsx), plain);
        }
        assert_eq!(
            formula_from_xlsx("='_xlfn.Sheet'!A1+_xlfn.FUTURE(1)"),
            "='_xlfn.Sheet'!A1+FUTURE(1)"
        );
    }

    #[test]
    fn functions_passed_by_name_are_eta_lambdas() {
        // Excel reads a function passed by its name only with `_xleta.`; a
        // cell such as LOG10 and a logical value are no function.
        let cases = [
            (
                "=GROUPBY(A1:B9,C1:C9,SUM)",
                "=_xlfn.GROUPBY(A1:B9,C1:C9,_xleta.SUM)",
            ),
            (
                "=PIVOTBY(A1:A9,B1:B9,C1:C9,average,0)",
                "=_xlfn.PIVOTBY(A1:A9,B1:B9,C1:C9,_xleta.average,0)",
            ),
            ("=MAP(A1:A3,ABS)", "=_xlfn.MAP(A1:A3,_xleta.ABS)"),
            (
                "=LET(f,SUM,f(A1:A3))",
                "=_xlfn.LET(_xlpm.f,_xleta.SUM,_xlpm.f(A1:A3))",
            ),
            (
                "=INDEX(GROUPBY({\"a\";\"b\"},{1;2},SUM),1,2)=4",
                "=INDEX(_xlfn.GROUPBY({\"a\";\"b\"},{1;2},_xleta.SUM),1,2)=4",
            ),
            ("=SUM(LOG10,TRUE)+Rate", "=SUM(LOG10,TRUE)+Rate"),
        ];
        for (plain, xlsx) in cases {
            assert_eq!(formula_to_xlsx(plain), xlsx);
            assert_eq!(formula_to_xlsx(xlsx), xlsx);
            assert_eq!(formula_from_xlsx(xlsx), plain);
        }
    }

    /// Excel 16.0.20625 names the table of every reference in a file, writes
    /// the formula's row as `#This Row` and a whole table as `Sales[]`, and
    /// leaves `@` in a column name alone. Inside the table it shows a column
    /// and a cell without the table's name.
    #[test]
    fn table_references_are_spelled_apart_in_files() {
        let anywhere = [
            ("=Sales[@h]*2", "=Sales[[#This Row],[h]]*2"),
            (
                "=SUM(Sales[@[h]:[q r]])",
                "=SUM(Sales[[#This Row],[h]:[q r]])",
            ),
            ("=SUM(Sales[@])", "=SUM(Sales[#This Row])"),
            ("=Sales[@[Qty '[kg']]]", "=Sales[[#This Row],[Qty '[kg']]]"),
            ("=SUM(Sales[a'@b])", "=SUM(Sales[a@b])"),
            ("=Sales[@['@x]]", "=Sales[[#This Row],[@x]]"),
            (
                "=SUM(Sales[[#Headers],[#Data],[h]:[q]])",
                "=SUM(Sales[[#Headers],[#Data],[h]:[q]])",
            ),
            ("=SUM(Sales[It''s '#1])", "=SUM(Sales[It''s '#1])"),
            ("=[1]Annual!C10", "=[1]Annual!C10"),
        ];
        let inside = [
            (
                "=[@h]*[@[q r]]",
                "=Sales[[#This Row],[h]]*Sales[[#This Row],[q r]]",
            ),
            ("=SUM([h])", "=SUM(Sales[h])"),
            ("=SUM(Sales[@])", "=SUM(Sales[#This Row])"),
            ("=SUM(Sales[@[h]:[q]])", "=SUM(Sales[[#This Row],[h]:[q]])"),
            ("=Sales[[#Totals],[h]]", "=Sales[[#Totals],[h]]"),
            ("=Costs[@h]", "=Costs[[#This Row],[h]]"),
        ];
        without_workbook(|shapes| {
            let cases = anywhere.map(|(shown, xlsx)| (shown, xlsx, ""));
            let in_table = inside.map(|(shown, xlsx)| (shown, xlsx, "Sales"));
            for (shown, xlsx, holder) in cases.into_iter().chain(in_table) {
                let tables = FormulaTables::new(&[], holder);
                let to = changed_formula_to_xlsx(shown, &tables, shapes);
                assert_eq!(to.as_deref().unwrap_or(shown), xlsx, "{shown}");
                let from = changed_formula_from_xlsx(xlsx, &tables);
                assert_eq!(from.as_deref().unwrap_or(xlsx), shown, "{xlsx}");
            }
            // As Sheetwrite 0.8.1 wrote it.
            let in_sales = FormulaTables::new(&[], "Sales");
            assert_eq!(changed_formula_from_xlsx("=[@h]*2", &in_sales), None);
            for (xlsx, shown) in [
                ("=SUM(Sales[])", "=SUM(Sales)"),
                ("=Sales[]", "=@Sales"),
                ("=Sales[h]*2", "=@Sales[h]*2"),
                ("=Sales[[h]:[q]]", "=@Sales[[h]:[q]]"),
                ("=Sales[[#Totals],[h]]", "=Sales[[#Totals],[h]]"),
            ] {
                let read =
                    changed_formula_from_legacy_xlsx(xlsx, &FormulaTables::default(), shapes);
                assert_eq!(read.as_deref().unwrap_or(xlsx), shown, "{xlsx}");
            }
        });
    }

    /// Excel 16.0.20625 takes these spellings and writes them in their usual
    /// form, or refuses them.
    #[test]
    fn typed_table_references_get_their_usual_form_or_are_refused() {
        without_workbook(|shapes| {
            for (typed, xlsx) in [
                ("=SUM(Sales[@h:q])", "=SUM(Sales[[#This Row],[h]:[q]])"),
                ("=SUM(Sales[[#All],h])", "=SUM(Sales[[#All],[h]])"),
                (
                    "=SUM(Sales[[h],[#Data],[#Data]])",
                    "=SUM(Sales[[#Data],[h]])",
                ),
                (
                    "=SUM(Sales[ [#Totals] , [#Data] , [h]:[q] ])",
                    "=SUM(Sales[[#Data],[#Totals],[h]:[q]])",
                ),
            ] {
                let to = changed_formula_to_xlsx(typed, &FormulaTables::default(), shapes);
                assert_eq!(to.as_deref(), Some(xlsx), "{typed}");
            }
            for refused in [
                "[[h],[q]]",
                "[[#All],[#Data]]",
                "[[#All],[h],q]",
                "[h",
                "[]]",
                "[[h]:]",
            ] {
                assert!(
                    read_brackets(refused, TableSpelling::Typed).is_err(),
                    "{refused}"
                );
            }
        });
    }

    /// Excel 16.0.20625 saves a table's name alone as `Sales[]`; it reads the
    /// name without brackets in a file as `#NAME?`.
    #[test]
    fn a_whole_table_has_brackets_in_files() {
        let names = ["Sales".to_owned(), "Été".to_owned()];
        let tables = FormulaTables::new(&names, "");
        without_workbook(|shapes| {
            for (shown, xlsx) in [
                ("=SUM(Sales)", "=SUM(Sales[])"),
                ("=ROWS(Sales Été)", "=ROWS(Sales[] Été[])"),
                ("=COUNTA(@Sales)", "=COUNTA(_xlfn.SINGLE(Sales[]))"),
                ("=SUM(Sales[h])+Costs", "=SUM(Sales[h])+Costs"),
                ("=Sales!A1&\"Sales\"", "=Sales!A1&\"Sales\""),
                (
                    "=LET(Sales,1,Sales)+SUM(Sales)",
                    "=_xlfn.LET(_xlpm.Sales,1,_xlpm.Sales)+SUM(Sales[])",
                ),
            ] {
                let to = changed_formula_to_xlsx(shown, &tables, shapes);
                assert_eq!(to.as_deref().unwrap_or(shown), xlsx, "{shown}");
                let from = changed_formula_from_xlsx(xlsx, &tables);
                assert_eq!(from.as_deref().unwrap_or(xlsx), shown, "{xlsx}");
            }
        });
    }

    #[test]
    fn trimrange_is_a_future_function() {
        // Excel 365 stores TRIMRANGE as `_xlfn.TRIMRANGE`; without the prefix
        // it reads a defined name and shows `#NAME?`.
        let xlsx = "=ROWS(_xlfn.TRIMRANGE({1;2}))";
        assert_eq!(formula_to_xlsx("=ROWS(TRIMRANGE({1;2}))"), xlsx);
        assert_eq!(formula_from_xlsx(xlsx), "=ROWS(TRIMRANGE({1;2}))");
    }

    /// Excel 16.0.20625 stores a trim reference as a `_xlfn._TRO_*` call
    /// around its range, and the range operator as it is typed. A result
    /// that covers cells is a dynamic array, as Excel marks it.
    #[test]
    fn trim_references_are_calls_and_range_chains_stay_as_typed() {
        let cases = [
            ("=C1:.C8", "=_xlfn._TRO_TRAILING(C1:C8)"),
            ("=C1.:C8", "=_xlfn._TRO_LEADING(C1:C8)"),
            ("=ROWS(C.:.C)", "=ROWS(_xlfn._TRO_ALL(C:C))"),
            ("=ROWS(1:.8)", "=ROWS(_xlfn._TRO_TRAILING(1:8))"),
            (
                "=ROWS('Q1 Data'!$C$1.:.C8)",
                "=ROWS(_xlfn._TRO_ALL('Q1 Data'!$C$1:C8))",
            ),
            (
                "=ROWS([1]Sheet1!C1:.C8)",
                "=ROWS(_xlfn._TRO_TRAILING([1]Sheet1!C1:C8))",
            ),
            ("=ROWS(C1:.C4:C8)", "=ROWS(_xlfn._TRO_TRAILING(C1:C4):C8)"),
            (
                "=COUNTIF(C1:.C8,\">1\")",
                "=COUNTIF(_xlfn._TRO_TRAILING(C1:C8),\">1\")",
            ),
            ("=SUM(A1:A2:A3)", "=SUM(A1:A2:A3)"),
            (
                "=SUM(A1:XLOOKUP(3,A1:A5,A1:A5))",
                "=SUM(A1:_xlfn.XLOOKUP(3,A1:A5,A1:A5))",
            ),
            ("=ROWS(A1:Y1#)", "=ROWS(_xlfn.ANCHORARRAY(A1:Y1))"),
            (
                "=ROWS(Data!$A$1:Y1#)",
                "=ROWS(_xlfn.ANCHORARRAY(Data!$A$1:Y1))",
            ),
        ];
        for (plain, xlsx) in cases {
            assert_eq!(formula_to_xlsx(plain), xlsx, "{plain}");
            assert_eq!(formula_from_xlsx(xlsx), plain, "{xlsx}");
        }
        assert_eq!(
            formula_to_xlsx("=ROWS(C1 .:. C8)"),
            "=ROWS(_xlfn._TRO_ALL(C1:C8))"
        );
        without_workbook(|shapes| {
            for formula in ["=A1:A2:A3", "=C1:.C8", "=A1:INDEX(A1:A5,3)", "=ROW(C1.:C8)"] {
                assert!(is_dynamic_array(formula, shapes), "{formula}");
            }
            for formula in ["=SUM(A1:A2:A3)", "=ROWS(C1:.C8)", "=SUM(A1:INDEX(A1:A5,3))"] {
                assert!(!is_dynamic_array(formula, shapes), "{formula}");
            }
            for (xlsx, shown) in [
                ("=ROWS(_xlfn._TRO_TRAILING(C1:C8))", "=ROWS(C1:.C8)"),
                ("=SUM(A1:A2:A3)", "=SUM(A1:A2:A3)"),
                ("=_xlfn.SINGLE((A1:A2:A3))", "=@(A1:A2:A3)"),
            ] {
                let read =
                    changed_formula_from_legacy_xlsx(xlsx, &FormulaTables::default(), shapes)
                        .unwrap_or_else(|| xlsx.to_owned());
                assert_eq!(read, shown, "{xlsx}");
            }
        });
    }

    #[test]
    fn legacy_formulas_show_where_excel_intersects_them() {
        // A formula as a file without dynamic-array metadata holds it, and as
        // dynamic-array Excel shows it.
        let cases = [
            ("=SUM(A1:A10)", "=SUM(A1:A10)"),
            ("=A1+A2", "=A1+A2"),
            ("=A1:A10", "=@A1:A10"),
            ("=INDEX(A1:A10,B1)", "=@INDEX(A1:A10,B1)"),
            ("=OFFSET(A1:A2,1,1)", "=@OFFSET(A1:A2,1,1)"),
            ("=_xlfn.SEQUENCE(3)", "=@SEQUENCE(3)"),
            ("=-A:A%", "=-@A:A%"),
            ("=Sheet2!A1:A3&\"x\"", "=@Sheet2!A1:A3&\"x\""),
            ("=Table1[[Q1]:[Q4]]", "=@Table1[[Q1]:[Q4]]"),
            ("=SUM(A1:A3*B1:B3)", "=SUM(@A1:A3*@B1:B3)"),
            (
                "=IF(A1:A3>0,B1:B3,ROW(C1:C3))",
                "=@IF(@A1:A3>0,B1:B3,@ROW(C1:C3))",
            ),
            (
                "=VLOOKUP(A1:A3,C:D,2,FALSE)",
                "=VLOOKUP(@A1:A3,C:D,2,FALSE)",
            ),
            (
                "=SUMPRODUCT((A1:A3>0)*B1:B3)",
                "=SUMPRODUCT((A1:A3>0)*B1:B3)",
            ),
            (
                "=LOOKUP(2,1/(A1:A9<>\"\"),A1:A9)",
                "=LOOKUP(2,1/(A1:A9<>\"\"),A1:A9)",
            ),
            ("=SUM(_xlfn.SINGLE(A1:A3))", "=SUM(@A1:A3)"),
            ("=SUM(TRANSPOSE(A1:B2))", "=SUM(TRANSPOSE(@A1:B2))"),
        ];
        without_workbook(|shapes| {
            for (xlsx, shown) in cases {
                let read =
                    changed_formula_from_legacy_xlsx(xlsx, &FormulaTables::default(), shapes)
                        .unwrap_or_else(|| xlsx.to_owned());
                assert_eq!(read, shown, "{xlsx}");
                assert!(!is_dynamic_array(shown, shapes), "{shown}");
                assert_eq!(formula_to_xlsx(shown), xlsx, "{shown}");
            }
            for formula in [
                "=A1:A10",
                "=SEQUENCE(3)",
                "=SUM(A1:A3*B1:B3)",
                "=INDEX(A1:A10,B1)",
                "=A1:A10+@A1:A10",
                // TRANSPOSE's argument is a value: a legacy formula
                // intersects it, and Excel shows #VALUE!.
                "=SUM(TRANSPOSE(A1:B2))",
            ] {
                assert!(is_dynamic_array(formula, shapes), "{formula}");
            }
        });
    }

    #[test]
    fn an_array_constant_stays_whole_inside_an_argument_that_takes_a_range() {
        let cases = [
            ("=SUM(COUNTIF(A1:A4,{4,6}))", "=SUM(COUNTIF(A1:A4,{4,6}))"),
            ("=COUNTIF(A1:A4,{4,6})", "=COUNTIF(A1:A4,@{4,6})"),
            ("=SUM(ABS({-1,-2}))", "=SUM(ABS({-1,-2}))"),
            ("=SUM(-{1,2})", "=SUM(-{1,2})"),
            ("={1,2,3}+1", "=@{1,2,3}+1"),
            ("=SUM({1,2,3}*{1;2})", "=SUM({1,2,3}*{1;2})"),
            ("=SUM({1,2,3}*A1:A3)", "=SUM({1,2,3}*@A1:A3)"),
            (
                "=SUM(LEN({\"a\",\"bc\"})*A1:A2)",
                "=SUM(LEN({\"a\",\"bc\"})*@A1:A2)",
            ),
            ("=SUM(IF(A1:A3>4,{1;2;3}))", "=SUM(IF(@A1:A3>4,{1;2;3}))"),
            (
                "=SUM(LARGE(B1:B4,ROW(A1:A2)))",
                "=SUM(LARGE(B1:B4,@ROW(A1:A2)))",
            ),
            (
                "=VLOOKUP(6,CHOOSE({1,2},A1:A4,B1:B4),2,FALSE)",
                "=VLOOKUP(6,CHOOSE({1,2},A1:A4,B1:B4),2,FALSE)",
            ),
            ("=INDEX(A1:B4,{1,2},1)", "=@INDEX(A1:B4,@{1,2},1)"),
            (
                "=SUM(VLOOKUP(6,A1:B4,{1,2},FALSE))",
                "=SUM(VLOOKUP(6,A1:B4,@{1,2},FALSE))",
            ),
            (
                "=SUM(IFERROR(ABS({1,2}),0))",
                "=SUM(@IFERROR(ABS({1,2}),0))",
            ),
            ("=IF({TRUE,FALSE},1,2)", "=@IF({TRUE,FALSE},1,2)"),
            ("=SUM(IF({1,0},A1:A4,B1:B4))", "=SUM(IF({1,0},A1:A4,B1:B4))"),
        ];
        without_workbook(|shapes| {
            for (xlsx, shown) in cases {
                let read =
                    changed_formula_from_legacy_xlsx(xlsx, &FormulaTables::default(), shapes)
                        .unwrap_or_else(|| xlsx.to_owned());
                assert_eq!(read, shown, "{xlsx}");
                assert!(!is_dynamic_array(shown, shapes), "{shown}");
                assert_eq!(formula_to_xlsx(shown), xlsx, "{shown}");
            }
        });
    }

    /// Pairs of a formula as typed and as Excel 16.0.20625 shows it from an old file: with an `@`
    /// exactly where a formula typed without it needs the array mark.
    fn assert_shown_as_recorded(recorded: &[(&str, &str)]) {
        without_workbook(|shapes| {
            for &(typed, shown) in recorded {
                let tables = FormulaTables::default();
                let read = changed_formula_from_legacy_xlsx(typed, &tables, shapes)
                    .unwrap_or_else(|| typed.to_owned());
                assert_eq!(read, shown, "{typed}");
                assert_eq!(is_dynamic_array(typed, shapes), typed != shown, "{typed}");
                assert!(!is_dynamic_array(shown, shapes), "{shown}");
                assert_eq!(formula_to_xlsx(shown), formula_to_xlsx(typed), "{shown}");
            }
        });
    }

    #[test]
    fn switch_takes_one_value_to_compare_and_sort_takes_its_index_whole() {
        assert_shown_as_recorded(&[
            ("=SUM(SWITCH(1,A1:A3,5,6))", "=SUM(SWITCH(1,@A1:A3,5,6))"),
            (
                "=SUMPRODUCT(SWITCH(1,A1:A3,5,6))",
                "=SUMPRODUCT(SWITCH(1,@A1:A3,5,6))",
            ),
            (
                "=SUM(SWITCH(1,9,5,A1:A3*1,7,6))",
                "=SUM(SWITCH(1,9,5,@A1:A3*1,7,6))",
            ),
            ("=SUM(SWITCH(1,1,A1:A3,6))", "=SUM(SWITCH(1,1,A1:A3,6))"),
            ("=SUM(SWITCH(1,2,5,A1:A3))", "=SUM(SWITCH(1,2,5,A1:A3))"),
            (
                "=SUM(SWITCH(1,{1,2},\"a\",\"e\"))",
                "=SUM(SWITCH(1,{1,2},\"a\",\"e\"))",
            ),
            (
                "=SUM(SORT(A1:B4,C1:C2*1,1,FALSE))",
                "=SUM(SORT(A1:B4,C1:C2*1,1,FALSE))",
            ),
            (
                "=SUM(SORT(A1:B4,1,C1:C3*1,FALSE))",
                "=SUM(SORT(A1:B4,1,C1:C3*1,FALSE))",
            ),
        ]);
    }

    /// They came after the array mark, so only another program writes them without it.
    #[test]
    fn array_functions_take_a_calculation_whole() {
        let whole = [
            "=SUM(SORTBY(A1:A4,B1:B4*1))",
            "=SUM(SORTBY(A1:A4*1,B1:B4))",
            "=SUM(SORTBY(A1:A4,B1:B4,1,C1:C4*1,1))",
            "=SUM(HSTACK(A1:A3*1,B1:B3))",
            "=SUM(HSTACK(A1:A3,B1:B3*1))",
            "=SUM(DROP(A1:A4*1,2))",
            "=SUM(TOCOL(A1:B3*1))",
            "=SUM(TOROW(A1:B3*1))",
            "=SUM(WRAPROWS(A1:A4*1,2))",
            "=SUM(WRAPCOLS(A1:A4*1,2))",
            "=SUM(EXPAND(A1:A3*1,5,1,0))",
            "=SUM(CHOOSECOLS(A1:B3*1,1))",
            "=SUM(CHOOSEROWS(A1:B3*1,1))",
            "=SUM(GROUPBY(A1:A4,B1:B4*1,SUM))",
            "=SUM(GROUPBY(A1:A4*1,B1:B4,SUM))",
            "=SUM(PIVOTBY(A1:A4*1,C1:C4,B1:B4,SUM))",
            "=SUM(PIVOTBY(A1:A4,C1:C4*1,B1:B4,SUM))",
            "=SUM(PIVOTBY(A1:A4,C1:C4,B1:B4*1,SUM))",
        ];
        assert_shown_as_recorded(&whole.map(|formula| (formula, formula)));
        assert_shown_as_recorded(&[
            (
                "=SUM(FILTER(A1:A4,B1:B4>1,C1:C4*1))",
                "=SUM(FILTER(A1:A4,B1:B4>1,@C1:C4*1))",
            ),
            (
                "=SUM(SORTBY(A1:A4,B1:B4,C1:C4*1))",
                "=SUM(SORTBY(A1:A4,B1:B4,@C1:C4*1))",
            ),
        ]);
    }

    #[test]
    fn a_formula_needs_the_mark_where_excel_shows_an_intersection() {
        assert_shown_as_recorded(&[
            ("=OFFSET(A1,{1,2},0)", "=OFFSET(A1,@{1,2},0)"),
            ("=CHOOSEROWS(A1:B4,A1:A2)", "=@CHOOSEROWS(A1:B4,@A1:A2)"),
            ("=N({1,2})", "=N(@{1,2})"),
            ("=SUM(N({1,2}))", "=SUM(N({1,2}))"),
            (
                "=SUM(UNIQUE(A1:A6,{FALSE,TRUE},FALSE))",
                "=SUM(UNIQUE(A1:A6,@{FALSE,TRUE},FALSE))",
            ),
            (
                "=SUM(LINEST(B1:B6,A1:A6,{TRUE,FALSE},FALSE))",
                "=SUM(LINEST(B1:B6,A1:A6,@{TRUE,FALSE},FALSE))",
            ),
            (
                "=AGGREGATE(14,4,A1:A6,{1,2})",
                "=AGGREGATE(14,4,A1:A6,@{1,2})",
            ),
            (
                "=SUM(CELL({\"row\",\"col\"},B2))",
                "=SUM(@CELL(@{\"row\",\"col\"},B2))",
            ),
            (
                "=HYPERLINK(\"http://a\",{\"x\",\"y\"})",
                "=@HYPERLINK(\"http://a\",{\"x\",\"y\"})",
            ),
            ("=INDEX(A1:C3,2,3)", "=INDEX(A1:C3,2,3)"),
            ("=INDEX(A1:C3,D1,2)", "=@INDEX(A1:C3,D1,2)"),
            (
                "=INDEX(A1:A3,MATCH(4,A1:A3,0))",
                "=INDEX(A1:A3,MATCH(4,A1:A3,0))",
            ),
            (
                "=SUMPRODUCT(IF(A1:A5>2,1,0))",
                "=SUMPRODUCT(IF(@A1:A5>2,1,0))",
            ),
            ("=SUMPRODUCT(ABS(A1:A5*2))", "=SUMPRODUCT(ABS(A1:A5*2))"),
            (
                "=SUMPRODUCT(VLOOKUP(A1:A5,A1:B5,2,FALSE))",
                "=SUMPRODUCT(VLOOKUP(@A1:A5,A1:B5,2,FALSE))",
            ),
            (
                "=SUMPRODUCT(SUBTOTAL(9,OFFSET(A1,A1:A5-1,0)))",
                "=SUMPRODUCT(SUBTOTAL(9,OFFSET(A1,A1:A5-1,0)))",
            ),
            ("=IF(A1=1,A1:A5,B1:B5)", "=@IF(A1=1,A1:A5,B1:B5)"),
            ("=CHOOSE({1,2},A1:A2,B1:B2)", "=@CHOOSE(@{1,2},A1:A2,B1:B2)"),
            ("=SUM(A1:A1*2)", "=SUM(@A1:A1*2)"),
            ("=XMATCH(6,A1:A5*2)", "=XMATCH(6,A1:A5*2)"),
            ("=MATCH(6,A1:A5*2,0)", "=MATCH(6,@A1:A5*2,0)"),
            ("=LET(x,{1,2},x)", "=@LET(x,{1,2},x)"),
            ("=LET(x,{1,2},SUM(x))", "=LET(x,{1,2},SUM(x))"),
            ("=SUM(LET(v,{1,2},v+1))", "=SUM(LET(v,{1,2},@v+1))"),
            (
                "=SUM(MAP({1,2},LAMBDA(v,v*2)))",
                "=SUM(MAP({1,2},LAMBDA(v,@v*2)))",
            ),
            (
                "=REDUCE({0,10},A1:A6,LAMBDA(a,v,a+v))",
                "=@REDUCE({0,10},A1:A6,LAMBDA(a,v,@a+@v))",
            ),
        ]);
    }

    #[test]
    fn filterxml_where_arrays_are_taken_is_saved_as_a_dynamic_array() {
        let xlsx = "=TYPE(_xlfn.FILTERXML(\"<r><a>1</a><a>2</a></r>\",\"//a\"))";
        let shown = "=TYPE(@FILTERXML(\"<r><a>1</a><a>2</a></r>\",\"//a\"))";
        without_workbook(|shapes| {
            assert_eq!(
                changed_formula_from_legacy_xlsx(xlsx, &FormulaTables::default(), shapes)
                    .as_deref(),
                Some(shown)
            );
            assert!(is_dynamic_array(
                "=TYPE(FILTERXML(\"<r><a>1</a><a>2</a></r>\",\"//a\"))",
                shapes
            ));
        });
    }
    #[test]
    fn joined_batches_return_only_changed_sources() {
        let cases = [
            (Vec::new(), Vec::new(), Vec::new()),
            (vec!["", "=A1+B1", "=\"😀\"", ""], Vec::new(), Vec::new()),
            (
                vec!["=\"😀\"", "=IFNA(1,2)", "", "='😀'!A1#"],
                vec![1, 3],
                vec!["=_xlfn.IFNA(1,2)", "=_xlfn.ANCHORARRAY('😀'!A1)"],
            ),
        ];
        for (sources, indices, formulas) in cases {
            let mut end = 0;
            let ends: Vec<u32> = sources
                .iter()
                .map(|source| {
                    end += u32::try_from(source.encode_utf16().count()).unwrap();
                    end
                })
                .collect();
            let joined = sources.concat();
            let mut changed_indices = vec![u32::MAX; ends.len()];
            let changed = changed_formula_batch(
                &joined,
                &ends,
                Conversion::Export,
                &FormulaTables::default(),
                &mut changed_indices,
            )
            .unwrap();
            assert_eq!(changed_indices[..changed.len()], indices);
            assert_eq!(changed, formulas);
        }
        let mut imported_indices = [u32::MAX; 2];
        let imported = changed_formula_batch(
            "=\"😀\"=_xlfn.IFNA(1,2)",
            &[5, 21],
            Conversion::Import,
            &FormulaTables::default(),
            &mut imported_indices,
        )
        .unwrap();
        assert_eq!(imported_indices[..imported.len()], [1]);
        assert_eq!(imported, vec!["=IFNA(1,2)"]);
    }
    #[test]
    fn one_pass_export_matches_the_conversion_and_the_array_check() {
        let sources = [
            "",
            "=A1+B1",
            "=\"😀\"",
            "=IFNA(1,2)",
            "='😀'!A1#",
            "=LET(x,1,LAMBDA(y,x+y)(2))",
            "=AVERAGE(A1:A3)+power(2,3)",
            "=A1:A10",
            "=@A1:A10",
            "=SUM(@A1:A3*@B1:B3)",
            "=A1:A10+@A1:A10",
            "=@INDEX(A1:A10,B1)+SEQUENCE(3)",
            "=SUM(A1:A3*B1:B3)",
            "=IF(C2>500,\"high\",\"low\")",
            "=SUMPRODUCT((A1:A3>0)*B1:B3)",
            "=SUM(",
        ];
        let mut end = 0;
        let ends: Vec<u32> = sources
            .iter()
            .map(|source| {
                end += u32::try_from(source.encode_utf16().count()).unwrap();
                end
            })
            .collect();
        let joined = sources.concat();

        let mut converted_indices = vec![u32::MAX; ends.len()];
        let converted = changed_formula_batch(
            &joined,
            &ends,
            Conversion::Export,
            &FormulaTables::default(),
            &mut converted_indices,
        )
        .unwrap();
        let arrays = array_formula_batch(&joined, &ends).unwrap();
        let mut changed_indices = vec![u32::MAX; ends.len()];
        let mut dynamic_arrays = vec![u8::MAX; ends.len()];
        let changed = export_formula_batch(
            &joined,
            &ends,
            &FormulaTables::default(),
            &mut changed_indices,
            &mut dynamic_arrays,
        )
        .unwrap();

        assert_eq!(changed, converted);
        assert_eq!(changed_indices, converted_indices);
        let flagged: Vec<u32> = (0..)
            .zip(&dynamic_arrays)
            .filter(|&(_, &dynamic)| dynamic == 1)
            .map(|(index, _)| index)
            .collect();
        assert_eq!(flagged, arrays);
        assert!(dynamic_arrays.iter().all(|&dynamic| dynamic <= 1));
    }

    #[test]
    fn joined_batches_reject_incomplete_or_split_ends() {
        for (source, ends) in [
            ("=A1", vec![]),
            ("=A1", vec![2]),
            ("=A1", vec![4]),
            ("=A1", vec![2, 1, 3]),
            ("😀=A1", vec![1, 5]),
            ("😀=A1", vec![6]),
        ] {
            let mut changed_indices = vec![0; ends.len()];
            assert!(changed_formula_batch(
                source,
                &ends,
                Conversion::Export,
                &FormulaTables::default(),
                &mut changed_indices
            )
            .is_err());
            let mut dynamic_arrays = vec![0; ends.len()];
            assert!(export_formula_batch(
                source,
                &ends,
                &FormulaTables::default(),
                &mut changed_indices,
                &mut dynamic_arrays
            )
            .is_err());
        }
        assert!(changed_formula_batch(
            "=IFNA(1,2)",
            &[10],
            Conversion::Export,
            &FormulaTables::default(),
            &mut []
        )
        .is_err());
        assert!(export_formula_batch(
            "=IFNA(1,2)",
            &[10],
            &FormulaTables::default(),
            &mut [0],
            &mut []
        )
        .is_err());
    }
}
