//! Formula text to and from XLSX (OOXML) spelling: the `_xlfn.`, `_xlws.`,
//! `_xlpm.` and `_xleta.` prefixes, `_xlfn.ANCHORARRAY(A1)` for the spill
//! `A1#` and `_xlfn.SINGLE(A1:A9)` for the implicit intersection `@A1:A9`;
//! where Excel reads a formula without dynamic-array metadata with implicit
//! intersection; table references, which a file spells apart ([`table_references`]);
//! and the check of which formulas an XLSX file marks as
//! dynamic arrays. The conversion works on the lexer's tokens, so it lives
//! beside the lexer, not in the workbook transport.

use crate::calc::{lookup_func, parse, parse_a1, value_args, Ast, Func, TableColumns, Tok};
use crate::eval::{ast_produces_array, Shapes};
use crate::formula_tokens::{lex_tolerant, Spanned};
use crate::sheet_handle::SheetHandle;
use crate::store::names::{Bindings, NameScope};
use wasm_bindgen::prelude::wasm_bindgen;

/// The error of a batch with more sources than a `u32` index counts.
const TOO_MANY_SOURCES: &str = "XLSX formula batch has too many sources";

mod prefixes;
mod table_references;
mod trim_refs;

use prefixes::{future_prefix, is_eta_lambda, strip_prefix};
use table_references::{
    bare_table_at, row_of_column, table_ref_from_xlsx, table_ref_to_xlsx, FormulaTables,
};
use trim_refs::{trim_ref_from_xlsx, trim_ref_to_xlsx, Respelled};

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

/// Where the cell reference at token `cell` starts, its sheet qualifier
/// (`Sheet1!A1`) included, so the qualifier is copied as written and never
/// read as a function name. `None` when the token is not a cell reference.
fn reference_start(tokens: &[Spanned<'_>], cell: usize) -> Option<usize> {
    let token = tokens.get(cell)?;
    parse_a1(identifier(token)?)?;
    if cell >= 2 && matches!(tokens[cell - 1].tok, Ok(Tok::Bang)) {
        return matches!(tokens[cell - 2].tok, Ok(Tok::Ident(_, _)))
            .then_some(tokens[cell - 2].start);
    }
    Some(token.start)
}

/// Where the reference that the `#` after `cell` follows starts: the cell,
/// or the written range that ends with it (`A1:Y1#`, which Excel writes as
/// `_xlfn.ANCHORARRAY(A1:Y1)`), with its sheet. A cell after a chain
/// (`A1:A2:Y1#`) is the anchor alone, as the formula reads it.
fn spill_reference_start(tokens: &[Spanned<'_>], cell: usize) -> Option<usize> {
    let start = reference_start(tokens, cell)?;
    let ends_range = start == tokens[cell].start
        && cell >= 2
        && matches!(tokens[cell - 1].tok, Ok(Tok::Colon))
        && !(cell >= 3 && matches!(tokens[cell - 3].tok, Ok(Tok::Colon)));
    Some(
        ends_range
            .then(|| reference_start(tokens, cell - 2))
            .flatten()
            .unwrap_or(start),
    )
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
    let start = reference_start(tokens, cell)?;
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
}

impl<'t, 's> TokenView<'t, 's> {
    fn new(tokens: &'t [Spanned<'s>]) -> Self {
        let mut closes = vec![usize::MAX; tokens.len()];
        let mut open = Vec::new();
        for (index, token) in tokens.iter().enumerate() {
            if matches!(token.tok, Ok(Tok::LParen | Tok::LBrace)) {
                open.push(index);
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
        Self { tokens, closes }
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

    /// The bytes of the tokens from `start` to `end`, exclusive.
    fn bytes(&self, start: usize, end: usize) -> Option<(usize, usize)> {
        let first = self.tokens.get(start)?;
        let last = self.tokens.get(end.checked_sub(1)?)?;
        Some((first.start, last.end))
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
            return Some(self.close(start + 1)? + 1);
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
            } else {
                // A token inside the current argument.
            }
            at += 1;
        }
        arguments.push((first, close));
        Some(arguments)
    }
}

/// The tokens from the first index to the second, exclusive.
type TokenSpan = (usize, usize);

/// Where an operand stands for Excel's legacy evaluation, which reads a
/// formula without dynamic-array metadata: the value, reference and array
/// operand classes of [MS-XLS] 2.2.2 (formulas).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Position {
    /// The formula's result, an operator's operand or an argument that takes
    /// one value: a range or an array here is intersected.
    Value,
    /// The same inside an argument that takes a range, as in
    /// `SUM(COUNTIF(A1:A9,{4,6}))`: a range is intersected, an array is not.
    InnerValue,
    /// An argument that takes a range as it is, such as SUM's.
    Reference,
    /// An argument that Excel evaluates as an array, such as SUMPRODUCT's:
    /// nothing inside it is intersected.
    Array,
}

impl Position {
    /// Where an operator's operand stands when the operator is here.
    const fn of_operand(self) -> Self {
        match self {
            Self::Array => Self::Array,
            Self::Value => Self::Value,
            Self::InnerValue | Self::Reference => Self::InnerValue,
        }
    }
}

/// Excel's functions that can return a range of several cells whatever their
/// arguments; legacy evaluation intersects each call at a value position, as
/// `=@INDEX(A1:A10,B1)` shows ([functions that return ranges or
/// arrays](https://support.microsoft.com/en-us/office/excel-functions-that-return-ranges-or-arrays-7d1970e2-cbaa-4279-b59c-b9dd3900fc69)).
const REFERENCE_FUNCTIONS: [&str; 3] = ["INDEX", "INDIRECT", "OFFSET"];

/// Functions that Excel reduces to one value even where a range is taken.
const ONE_VALUE_FUNCTIONS: [&str; 5] = ["COLUMN", "FILTERXML", "IFERROR", "IFNA", "ROW"];

const CHOICE_FUNCTIONS: [&str; 4] = ["CHOOSE", "IF", "IFS", "SWITCH"];

/// Excel's functions that can return a range or an array: they never run once
/// for each element of an array constant.
const RANGE_OR_ARRAY_RESULTS: [&str; 30] = [
    "CELL",
    "DROP",
    "EXPAND",
    "FILTERXML",
    "GROWTH",
    "HLOOKUP",
    "HYPERLINK",
    "INDEX",
    "INDIRECT",
    "LINEST",
    "LOGEST",
    "MAKEARRAY",
    "MUNIT",
    "OFFSET",
    "RANDARRAY",
    "REGEXEXTRACT",
    "SEQUENCE",
    "SORT",
    "SORTBY",
    "TAKE",
    "TEXTSPLIT",
    "TOCOL",
    "TOROW",
    "TREND",
    "TRIMRANGE",
    "UNIQUE",
    "VLOOKUP",
    "WRAPCOLS",
    "WRAPROWS",
    "XLOOKUP",
];

/// A function's name, then the first and last index of its arguments that
/// Excel evaluates as arrays.
type ArrayArguments = (&'static str, u8, u8);

/// The arguments that Excel evaluates as arrays even in a legacy formula, so
/// nothing inside them is intersected: SUMPRODUCT's, the matrix and paired
/// statistics functions', LOOKUP's vectors and INDEX's array (the
/// array-class parameters of Excel's function table).
const ARRAY_ARGUMENTS: [ArrayArguments; 39] = [
    ("AGGREGATE", 2, u8::MAX),
    ("CHISQ.TEST", 0, u8::MAX),
    ("CHITEST", 0, u8::MAX),
    ("CORREL", 0, u8::MAX),
    ("COVAR", 0, u8::MAX),
    ("COVARIANCE.P", 0, u8::MAX),
    ("COVARIANCE.S", 0, u8::MAX),
    ("F.TEST", 0, u8::MAX),
    ("FILTER", 0, 1),
    ("FORECAST", 1, u8::MAX),
    ("FORECAST.LINEAR", 1, u8::MAX),
    ("FREQUENCY", 0, u8::MAX),
    ("FTEST", 0, u8::MAX),
    ("GROWTH", 0, 2),
    ("INDEX", 0, 0),
    ("INTERCEPT", 0, u8::MAX),
    ("IRR", 0, 0),
    ("LINEST", 0, 2),
    ("LOGEST", 0, 2),
    ("LOOKUP", 1, u8::MAX),
    ("MDETERM", 0, u8::MAX),
    ("MINVERSE", 0, u8::MAX),
    ("MIRR", 0, 0),
    ("MMULT", 0, u8::MAX),
    ("MODE", 0, u8::MAX),
    ("MODE.MULT", 0, u8::MAX),
    ("MODE.SNGL", 0, u8::MAX),
    ("PEARSON", 0, u8::MAX),
    ("PROB", 0, 1),
    ("RSQ", 0, u8::MAX),
    ("SLOPE", 0, u8::MAX),
    ("STEYX", 0, u8::MAX),
    ("SUMPRODUCT", 0, u8::MAX),
    ("SUMX2MY2", 0, u8::MAX),
    ("SUMX2PY2", 0, u8::MAX),
    ("SUMXMY2", 0, u8::MAX),
    ("T.TEST", 0, 1),
    ("TREND", 0, 2),
    ("TTEST", 0, 1),
];

/// Whether Excel evaluates the argument at `index` of a call of `name` as an
/// array ([`ARRAY_ARGUMENTS`]).
fn array_argument(name: &str, index: usize) -> bool {
    ARRAY_ARGUMENTS.iter().any(|&(function, first, last)| {
        function == name && usize::from(first) <= index && index <= usize::from(last)
    })
}

fn argument_position(name: &str, func: Option<Func>, index: usize, call: Position) -> Position {
    if call == Position::Array || array_argument(name, index) {
        return Position::Array;
    }
    let chosen = match name {
        "IF" | "CHOOSE" | "SWITCH" => index > 0,
        "IFS" => index % 2 == 1,
        _ => false,
    };
    if chosen && call == Position::Reference {
        return Position::Reference;
    }
    if CHOICE_FUNCTIONS.contains(&name) || matches!(name, "IFERROR" | "IFNA") {
        return Position::InnerValue;
    }
    let takes_value = match name {
        "INDIRECT" | "TRANSPOSE" => true,
        "INDEX" | "OFFSET" => index > 0,
        _ => func.is_some_and(|known| value_args(known).takes(index)),
    };
    if !takes_value {
        Position::Reference
    } else if RANGE_OR_ARRAY_RESULTS.contains(&name) {
        Position::Value
    } else {
        call.of_operand()
    }
}

/// Whether a parsed operand can stand for more than one value: a range of
/// several cells, a table column, a spill or an array of several values.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node is as the shape check says; listing them adds nothing"
)]
fn stands_for_many(ast: &Ast, shapes: Shapes<'_>) -> bool {
    match ast {
        Ast::Range(row_start, col_start, row_end, col_end, _)
        | Ast::AbsRange(_, row_start, col_start, row_end, col_end, _) => {
            row_start != row_end || col_start != col_end
        }
        Ast::SheetRange(range) => {
            range.row_start != range.row_end || range.col_start != range.col_end
        }
        Ast::UnresolvedStructured(reference) => {
            reference.brackets.rows.spans_rows()
                || !matches!(reference.brackets.columns, TableColumns::One(_))
        }
        Ast::Array(array) => array.values.len() > 1,
        _ => ast_produces_array(ast, shapes),
    }
}

/// An `@` that a formula writes.
struct ExplicitIntersection {
    /// The byte where the `@` is.
    at: usize,
    /// Whether legacy evaluation intersects its operand anyway: it stands at
    /// a value position and can stand for more than one value, so a legacy
    /// import puts the `@` back.
    restored: bool,
}

/// How Excel's legacy evaluation reads a formula: where it intersects, which
/// dynamic-array Excel shows with `@` ([implicit intersection
/// operator](https://support.microsoft.com/en-us/office/implicit-intersection-operator-ce3be07b-0101-4450-a24e-c1c999be2b34)).
struct LegacyReading {
    /// The operands that legacy evaluation intersects and that have no `@`.
    implicit: Vec<ImplicitIntersection>,
    /// The `@` the formula writes.
    explicit: Vec<ExplicitIntersection>,
}

/// An operand that legacy evaluation intersects and that has no `@`.
struct ImplicitIntersection {
    /// The byte where the operand starts.
    start: usize,
    /// The byte where the operand ends.
    end: usize,
    /// Whether `@` needs parentheses to take all of the operand, an
    /// intersection such as `A1:C3 B2:D4`.
    grouped: bool,
}

impl LegacyReading {
    /// The reading of the formula in `view`, or `None` when its tokens are
    /// not one formula that this reading follows.
    fn of(view: &TokenView<'_, '_>, source: &str, shapes: Shapes<'_>) -> Option<Self> {
        if view.tokens.iter().any(|token| token.tok.is_err()) {
            return None;
        }
        let mut walk = LegacyWalk {
            view,
            source,
            shapes,
            reading: Self {
                implicit: Vec::new(),
                explicit: Vec::new(),
            },
        };
        walk.expression(0, view.tokens.len(), Position::Value)?;
        Some(walk.reading)
    }

    /// Whether Excel must read the formula as a dynamic array: legacy
    /// evaluation would intersect an operand that has no `@`.
    const fn is_dynamic(&self) -> bool {
        !self.implicit.is_empty()
    }

    /// Whether a legacy import puts back the `@` at byte `at`.
    fn restores(&self, at: usize) -> bool {
        self.explicit
            .iter()
            .any(|explicit| explicit.at == at && explicit.restored)
    }

    /// The `@` to insert before each intersected operand from byte `from`
    /// to byte `to`.
    fn insertions(&self, from: usize, to: usize) -> Vec<Edit<'static>> {
        let mut edits = Vec::new();
        for &ImplicitIntersection {
            start,
            end,
            grouped,
        } in &self.implicit
        {
            if start < from || end > to {
                continue;
            }
            add_edit(&mut edits, (start, start, if grouped { "@(" } else { "@" }));
            if grouped {
                add_edit(&mut edits, (end, end, ")"));
            }
        }
        edits
    }
}

/// The walk behind [`LegacyReading::of`], from the formula's result inward.
struct LegacyWalk<'a, 'n> {
    view: &'a TokenView<'a, 'a>,
    source: &'a str,
    shapes: Shapes<'n>,
    reading: LegacyReading,
}

impl LegacyWalk<'_, '_> {
    /// The tokens from `start` to `end` as one expression at `position`. An
    /// empty argument is an expression with nothing to intersect.
    fn expression(&mut self, start: usize, end: usize, position: Position) -> Option<()> {
        if start == end {
            return Some(());
        }
        let mut operands = Vec::new();
        let mut at = start;
        loop {
            let operand_end = self.view.operand_end(at).filter(|&found| found <= end)?;
            operands.push((at, operand_end));
            if operand_end == end {
                break;
            }
            let binary = matches!(
                self.view.tok(operand_end),
                Some(Tok::Op('+' | '-' | '*' | '/' | '^' | '&') | Tok::Cmp(_))
            );
            if !binary {
                return None;
            }
            at = operand_end + 1;
        }

        let each = if operands.len() > 1 {
            position.of_operand()
        } else {
            position
        };
        operands
            .into_iter()
            .try_for_each(|(first, last)| self.operand(first, last, each))
    }

    fn operand(&mut self, start: usize, end: usize, position: Position) -> Option<()> {
        let mut first = start;
        let mut last = end;
        let mut inner = position;
        while matches!(self.view.tok(first), Some(Tok::Op('+' | '-'))) {
            first += 1;
            inner = inner.of_operand();
        }
        while last > first && matches!(self.view.tok(last - 1), Some(Tok::Op('%'))) {
            last -= 1;
            inner = inner.of_operand();
        }

        if matches!(self.view.tok(first), Some(Tok::Op('@'))) {
            return self.explicit(first, last, inner);
        }
        if self.view.primary_end(first)? == last {
            return self.primary(first, last, inner);
        }
        // An intersection such as `A1:C3 B2:D4`, of references only.
        if matches!(inner, Position::Value | Position::InnerValue) && self.reads_many(first, last) {
            self.record(first, last, true);
        }
        Some(())
    }

    /// The `@` at token `at` and its operand up to `end`. The operand is one
    /// value already; the arguments inside it stand where they do, and an
    /// intersection holds references only.
    fn explicit(&mut self, at: usize, end: usize, position: Position) -> Option<()> {
        if self.view.intersection_end(at + 1)? != end {
            return None;
        }
        let restored = self.is_intersected(at + 1, end, position);
        self.reading.explicit.push(ExplicitIntersection {
            at: self.view.tokens.get(at)?.start,
            restored,
        });
        if self.view.primary_end(at + 1)? != end {
            return Some(());
        }
        let operand = if position == Position::Array {
            Position::Array
        } else {
            Position::Reference
        };
        match self.view.called_name(at + 1) {
            Some(name) if self.view.close(at + 2) == Some(end - 1) => {
                self.arguments(&name, at + 1, end, operand)
            }
            _ => self.primary(at + 1, end, operand),
        }
    }

    fn primary(&mut self, start: usize, end: usize, position: Position) -> Option<()> {
        let tok = self.view.tok(start)?;
        // A group or a call that the range operator joins to another
        // reference, as in `(A1):A3`, is read as the whole range below.
        let whole = |open: usize| self.view.close(open) == Some(end - 1);
        if matches!(tok, Tok::LParen) && whole(start) {
            // `(A1:B2,D1)`, a union, is one reference of several areas.
            return match self.view.arguments(start + 1, end - 1)?.as_slice() {
                &[(first, last)] => self.expression(first, last, position),
                _ => Some(()),
            };
        }
        if let Some(name) = self.view.called_name(start).filter(|_| whole(start + 1)) {
            return self.call(&name, start, end, position);
        }
        if self.is_intersected(start, end, position) {
            self.record(start, end, false);
        }
        Some(())
    }

    fn call(&mut self, name: &str, start: usize, end: usize, position: Position) -> Option<()> {
        self.arguments(name, start, end, position)?;
        if self.is_intersected(start, end, position) {
            self.record(start, end, false);
        }
        Some(())
    }

    fn arguments(
        &mut self,
        name: &str,
        start: usize,
        end: usize,
        position: Position,
    ) -> Option<()> {
        let func = lookup_func(name);
        let arguments = self.view.arguments(start + 2, end - 1)?;
        for (index, &(first, last)) in arguments.iter().enumerate() {
            self.expression(first, last, argument_position(name, func, index, position))?;
        }
        Some(())
    }

    fn is_intersected(&self, start: usize, end: usize, position: Position) -> bool {
        let called = self
            .view
            .called_name(start)
            .filter(|_| self.view.close(start + 1) == Some(end - 1));
        let is_reduced = |name: &str| ONE_VALUE_FUNCTIONS.contains(&name);
        let applies = match position {
            Position::Array => false,
            Position::Value => true,
            Position::InnerValue => match called.as_deref() {
                Some(name) => {
                    is_reduced(name)
                        || CHOICE_FUNCTIONS.contains(&name)
                        || REFERENCE_FUNCTIONS.contains(&name)
                }
                None => !matches!(self.view.tok(start), Some(Tok::LBrace)),
            },
            Position::Reference => called.as_deref().is_some_and(is_reduced),
        };
        applies && self.intersects(start, end)
    }

    /// Whether legacy evaluation intersects the operand from `start` to
    /// `end` at a value position: a call that can return a range of several
    /// cells, or an operand that can stand for more than one value.
    fn intersects(&self, start: usize, end: usize) -> bool {
        if let Some(name) = self.view.called_name(start) {
            if REFERENCE_FUNCTIONS.contains(&name.as_str()) {
                return true;
            }
            // In Excel, ROW and COLUMN of a range give one number per row or
            // column of it.
            let first_argument = self
                .view
                .arguments(start + 2, end - 1)
                .and_then(|arguments| arguments.first().copied());
            if matches!(name.as_str(), "ROW" | "COLUMN")
                && first_argument.is_some_and(|(first, last)| self.reads_many(first, last))
            {
                return true;
            }
        }
        self.reads_many(start, end)
    }

    /// Whether the operand from `start` to `end`, with the `@` recorded
    /// inside it, can stand for more than one value. One token other than a
    /// table column is one value, a cell or a name.
    fn reads_many(&self, start: usize, end: usize) -> bool {
        if end == start + 1 && !matches!(self.view.tok(start), Some(Tok::Structured(_))) {
            return false;
        }
        let Some((from, to)) = self.view.bytes(start, end) else {
            return false;
        };
        let edits = self.reading.insertions(from, to);
        edited(self.source, from, to, &edits)
            .and_then(|text| parse(&text).ok())
            .is_some_and(|ast| stands_for_many(&ast, self.shapes))
    }

    fn record(&mut self, start: usize, end: usize, grouped: bool) {
        if let Some((from, to)) = self.view.bytes(start, end) {
            self.reading.implicit.push(ImplicitIntersection {
                start: from,
                end: to,
                grouped,
            });
        }
    }
}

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

fn bare_tables(tokens: &[Spanned<'_>]) -> Vec<Edit<'static>> {
    (0..tokens.len())
        .filter_map(|index| bare_table_at(tokens, index))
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
    let tokens = lex_tolerant(text);
    let view = TokenView::new(&tokens);
    let mut edits = bare_tables(&tokens);
    let mut rows = Vec::new();
    if let Some(reading) = LegacyReading::of(&view, text, shapes) {
        rows = reading
            .implicit
            .iter()
            .filter_map(|operand| row_of_column(text, &tokens, (operand.start, operand.end)))
            .collect();
        for edit in reading.insertions(0, text.len()) {
            if rows.iter().all(|row: &Respelled| row.start != edit.0) {
                add_edit(&mut edits, edit);
            }
        }
    }
    for row in &rows {
        add_edit(&mut edits, (row.start, row.end, &row.text));
    }
    replaced(text, &edits).or(spelled)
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
        let Some(parameter) = identifier(&tokens[start]) else {
            continue;
        };
        let scope_start = if lambda {
            body.0
        } else {
            arguments
                .get(position + 2)
                .map_or(end, |argument| argument.0)
        };
        bindings.push(Binding {
            name: strip_prefix(parameter),
            declaration: start,
            start: scope_start,
            end,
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

/// Whether token `index` is the LET or LAMBDA name `name`.
fn is_local(bindings: &[Binding<'_>], index: usize, name: &str) -> bool {
    bindings.iter().any(|binding| {
        binding.name.eq_ignore_ascii_case(name)
            && (binding.declaration == index || (binding.start..binding.end).contains(&index))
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
    reading: Option<&LegacyReading>,
) -> Option<String> {
    if !source.contains('@') {
        return None;
    }
    let legacy = reading.is_some_and(|read| !read.is_dynamic());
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
        if legacy && reading.is_some_and(|read| read.restores(token.start)) {
            add_edit(&mut edits, (token.start, token.end, ""));
        } else if grouped {
            add_edit(&mut edits, (token.start, token.end, "_xlfn.SINGLE"));
        } else if let Some((_, operand_end)) = view.bytes(index + 1, end) {
            add_edit(&mut edits, (token.start, token.end, "_xlfn.SINGLE("));
            add_edit(&mut edits, (operand_end, operand_end, ")"));
        } else {
            // An operand with no source text stays as written.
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
    export_formula(source, tables, shapes).0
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
        let reference = trim_ref_to_xlsx(source, tokens, index + 1)
            .or_else(|| table_ref_to_xlsx(source, tokens, index, tables));
        if let Some(Respelled { start, end, text }) = reference {
            changed_output(&mut result, source, previous, start).push_str(&text);
            previous = end;
            continue;
        }
        if matches!(
            tokens.get(index + 1).map(|token| &token.tok),
            Some(Ok(Tok::Hash))
        ) {
            if let Some(start) = spill_reference_start(tokens, index) {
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
        if prefix.is_empty() || name.starts_with(prefix) {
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
    // With no workbook, a name stands for nothing.
    let bindings = Bindings::default();
    let shapes = Shapes::top(NameScope::new(&bindings, SheetHandle::from_raw(0)));
    let ascii = joined.is_ascii();
    let mut previous = (0, 0);
    let mut formulas = Vec::new();
    for (index, &end) in ends.iter().enumerate() {
        let source = batch_source(joined, &mut previous, end, ascii)?;
        let changed = match conversion {
            Conversion::Export => changed_formula_to_xlsx(source, tables, shapes),
            Conversion::Import => changed_formula_from_xlsx(source, tables),
            Conversion::ImportLegacy => changed_formula_from_legacy_xlsx(source, tables, shapes),
        };
        if let Some(converted) = changed {
            let Some(slot) = changed_indices.get_mut(formulas.len()) else {
                return Err("XLSX changed formula indices are shorter than the batch");
            };
            *slot = u32::try_from(index).ok().ok_or(TOO_MANY_SOURCES)?;
            formulas.push(converted);
        }
    }
    if previous.0 != joined.len() {
        return Err("XLSX formula ends do not cover the joined source");
    }
    Ok(formulas)
}

/// Convert joined formula sources, separated by cumulative UTF-16 ends (JavaScript string lengths).
/// Return only the changed formulas, and write their input indices to the front of
/// `changed_indices`, which holds at least one slot per source. Unchanged inputs keep their
/// JavaScript strings. An empty batch has empty text and ends. An end inside a surrogate pair or
/// outside the text fails.
#[wasm_bindgen(
    js_name = convertXlsxFormulas,
    return_description = "The text of each changed formula, in input order; throws when an end splits a surrogate pair or falls outside `joined`."
)]
#[expect(
    clippy::fn_params_excessive_bools,
    clippy::needless_pass_by_value,
    clippy::too_many_arguments,
    reason = "a WebAssembly export: JavaScript passes flat values and lists, without building an object per call"
)]
pub fn convert_xlsx_formulas(
    #[wasm_bindgen(
        param_description = "Every formula's text, one after another, without separators."
    )]
    joined: &str,
    #[wasm_bindgen(param_description = "Where each formula ends in `joined`, as a UTF-16 offset.")]
    ends: &[u32],
    #[wasm_bindgen(
        param_description = "`true` to write XLSX spelling (with `_xlfn.` and `_xlpm.` prefixes), `false` to read it."
    )]
    exporting: bool,
    #[wasm_bindgen(
        param_description = "When reading, `true` for cell formulas without dynamic-array metadata (no `cm`), which Excel reads with implicit intersection: they gain `@` where it applies, as `=A1:A10` reads as `=@A1:A10`."
    )]
    legacy: bool,
    #[wasm_bindgen(
        param_description = "The names of the workbook's tables. A file writes a whole table, `Sales`, as `Sales[]`, and only this tells it from other names."
    )]
    table_names: Vec<String>,
    #[wasm_bindgen(
        param_description = "The name of the table that holds the cells of all these formulas, or empty for none. A file writes `[@Price]` in table `Sales` as `Sales[[#This Row],[Price]]`."
    )]
    table: &str,
    #[wasm_bindgen(
        param_description = "Receives each changed formula's input index, from the start; needs a slot per formula."
    )]
    changed_indices: &mut [u32],
) -> Result<Vec<String>, wasm_bindgen::JsError> {
    let conversion = if exporting {
        Conversion::Export
    } else if legacy {
        Conversion::ImportLegacy
    } else {
        Conversion::Import
    };
    let tables = FormulaTables::new(&table_names, table);
    changed_formula_batch(joined, ends, conversion, &tables, changed_indices)
        .map_err(wasm_bindgen::JsError::new)
}

/// Whether Excel must read `source` as a dynamic array: its legacy reading
/// would intersect an operand that has no `@`, such as the result of
/// `=SEQUENCE(3)` or the ranges of `=SUM(A1:A3*B1:B3)`. A formula that the
/// reading does not follow counts when its result is an array.
fn is_dynamic_array(source: &str, shapes: Shapes<'_>) -> bool {
    let tokens = lex_tolerant(source);
    let view = TokenView::new(&tokens);
    let reading = LegacyReading::of(&view, source, shapes);
    dynamic_by_reading(reading.as_ref(), source, shapes)
}

/// [`is_dynamic_array`] given the formula's legacy reading, `None` when the
/// reading does not follow it.
fn dynamic_by_reading(reading: Option<&LegacyReading>, source: &str, shapes: Shapes<'_>) -> bool {
    reading.map_or_else(
        || parse(source).is_ok_and(|ast| ast_produces_array(&ast, shapes)),
        LegacyReading::is_dynamic,
    )
}

/// [`changed_formula_to_xlsx`] and [`is_dynamic_array`] of one formula: the
/// XLSX spelling when it changes, and whether Excel must read the formula as
/// a dynamic array.
fn export_formula(
    source: &str,
    tables: &FormulaTables<'_>,
    shapes: Shapes<'_>,
) -> (Option<String>, bool) {
    let tokens = lex_tolerant(source);
    tables.bracketed(source, &tokens).map_or_else(
        || export_tokens(source, &tokens, tables, shapes),
        |bracketed| {
            let (changed, dynamic) =
                export_tokens(&bracketed, &lex_tolerant(&bracketed), tables, shapes);
            (changed.or(Some(bracketed)), dynamic)
        },
    )
}

/// [`export_formula`] of a text already lexed into `tokens`, from one legacy
/// reading.
fn export_tokens(
    source: &str,
    tokens: &[Spanned<'_>],
    tables: &FormulaTables<'_>,
    shapes: Shapes<'_>,
) -> (Option<String>, bool) {
    let view = TokenView::new(tokens);
    let reading = LegacyReading::of(&view, source, shapes);
    let dynamic = dynamic_by_reading(reading.as_ref(), source, shapes);
    let changed = match changed_singles_in(source, &view, reading.as_ref()) {
        // The `@` spellings changed the text, so its names are found in the new text.
        Some(singles) => {
            changed_names_in(&singles, &lex_tolerant(&singles), tables).or(Some(singles))
        }
        None => changed_names_in(source, tokens, tables),
    };
    (changed, dynamic)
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
    // With no workbook, a name stands for nothing.
    let bindings = Bindings::default();
    let shapes = Shapes::top(NameScope::new(&bindings, SheetHandle::from_raw(0)));
    let ascii = joined.is_ascii();
    let mut previous = (0, 0);
    let mut formulas = Vec::new();
    for ((index, &end), dynamic_slot) in ends.iter().enumerate().zip(dynamic_arrays.iter_mut()) {
        let source = batch_source(joined, &mut previous, end, ascii)?;
        let (changed, dynamic) = export_formula(source, tables, shapes);
        *dynamic_slot = u8::from(dynamic);
        if let Some(converted) = changed {
            let Some(slot) = changed_indices.get_mut(formulas.len()) else {
                return Err("XLSX export formula buffers are shorter than the batch");
            };
            *slot = u32::try_from(index).ok().ok_or(TOO_MANY_SOURCES)?;
            formulas.push(converted);
        }
    }
    if previous.0 != joined.len() {
        return Err("XLSX formula ends do not cover the joined source");
    }
    Ok(formulas)
}

/// The input indices of the batch's sources that Excel must read as dynamic
/// arrays, in order. With no workbook a name stands for nothing.
fn array_formula_batch(joined: &str, ends: &[u32]) -> Result<Vec<u32>, &'static str> {
    let ascii = joined.is_ascii();
    let bindings = Bindings::default();
    let shapes = Shapes::top(NameScope::new(&bindings, SheetHandle::from_raw(0)));
    let mut previous = (0, 0);
    let mut arrays = Vec::new();
    for (index, &end) in ends.iter().enumerate() {
        let source = batch_source(joined, &mut previous, end, ascii)?;
        if is_dynamic_array(source, shapes) {
            arrays.push(u32::try_from(index).ok().ok_or(TOO_MANY_SOURCES)?);
        }
    }
    if previous.0 != joined.len() {
        return Err("XLSX formula ends do not cover the joined source");
    }
    Ok(arrays)
}

/// Find the formulas of a joined batch that an XLSX file must mark as
/// dynamic arrays: those whose result is an array, such as `=SEQUENCE(3)` or
/// `=A1:A3`, which Excel spills, and those that read a range as an array
/// where Excel's legacy evaluation would intersect it, such as
/// `=SUM(A1:A3*B1:B3)`. Each formula is read on its own, without a
/// workbook, so a name that stands for a range does not count. The batch is
/// split as in `convertXlsxFormulas`.
#[wasm_bindgen(
    js_name = xlsxArrayFormulas,
    return_description = "The input index of each formula that Excel must read as a dynamic array, ascending; throws when an end splits a surrogate pair or falls outside `joined`."
)]
pub fn xlsx_array_formulas(
    #[wasm_bindgen(
        param_description = "Every formula's text in editor spelling, one after another, without separators."
    )]
    joined: &str,
    #[wasm_bindgen(param_description = "Where each formula ends in `joined`, as a UTF-16 offset.")]
    ends: &[u32],
) -> Result<Vec<u32>, wasm_bindgen::JsError> {
    array_formula_batch(joined, ends).map_err(wasm_bindgen::JsError::new)
}

/// Write a joined batch of editor-spelling formulas for an XLSX file in one
/// pass: what `convertXlsxFormulas` returns when exporting, and the formulas
/// `xlsxArrayFormulas` lists, from one lexing of each formula. The batch is
/// split as in `convertXlsxFormulas`.
#[wasm_bindgen(
    js_name = exportXlsxFormulas,
    return_description = "The XLSX spelling of each changed formula, in input order; throws when an end splits a surrogate pair or falls outside `joined`."
)]
#[expect(
    clippy::needless_pass_by_value,
    clippy::too_many_arguments,
    reason = "a WebAssembly export: JavaScript passes flat values and lists, without building an object per call"
)]
pub fn export_xlsx_formulas(
    #[wasm_bindgen(
        param_description = "Every formula's text in editor spelling, one after another, without separators."
    )]
    joined: &str,
    #[wasm_bindgen(param_description = "Where each formula ends in `joined`, as a UTF-16 offset.")]
    ends: &[u32],
    #[wasm_bindgen(
        param_description = "The names of the workbook's tables. A file writes a whole table, `Sales`, as `Sales[]`, and only this tells it from other names."
    )]
    table_names: Vec<String>,
    #[wasm_bindgen(
        param_description = "The name of the table that holds the cells of all these formulas, or empty for none."
    )]
    table: &str,
    #[wasm_bindgen(
        param_description = "Receives each changed formula's input index, from the start; needs a slot per formula."
    )]
    changed_indices: &mut [u32],
    #[wasm_bindgen(
        param_description = "Receives 1 for each formula that Excel must read as a dynamic array and 0 for the others; needs a slot per formula."
    )]
    dynamic_arrays: &mut [u8],
) -> Result<Vec<String>, wasm_bindgen::JsError> {
    let tables = FormulaTables::new(&table_names, table);
    export_formula_batch(joined, ends, &tables, changed_indices, dynamic_arrays)
        .map_err(wasm_bindgen::JsError::new)
}

#[cfg(test)]
mod tests {
    use super::{
        array_formula_batch, changed_formula_batch, changed_formula_from_legacy_xlsx,
        changed_formula_from_xlsx, changed_formula_to_xlsx, export_formula_batch, is_dynamic_array,
        Conversion, FormulaTables,
    };
    use crate::calc::{read_brackets, TableSpelling};
    use crate::eval::Shapes;
    use crate::sheet_handle::SheetHandle;
    use crate::store::names::{Bindings, NameScope};

    /// Runs `read` with the shapes of formulas outside any workbook.
    fn without_workbook<R>(read: impl FnOnce(Shapes<'_>) -> R) -> R {
        let bindings = Bindings::default();
        read(Shapes::top(NameScope::new(
            &bindings,
            SheetHandle::from_raw(0),
        )))
    }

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
            for (xlsx, shown) in [
                ("=SUM(Sales[])", "=SUM(Sales)"),
                ("=Sales[]", "=@Sales"),
                ("=Sales[h]*2", "=Sales[@h]*2"),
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
                "=IF(@A1:A3>0,@B1:B3,@ROW(C1:C3))",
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
