//! Reference rewrites that replace only the text of references, so a
//! formula keeps the spacing, case and parentheses that its author wrote, as
//! Excel keeps them. Pasted and filled cells and conditional-format rules are
//! rewritten from their text alone; formulas and defined names in the store
//! are rewritten through their parse tree, and their references are then
//! written again from the tree. Each reference follows the rules of formulas
//! in the store (whole columns and rows, the `XFD1048576` sheet edge, `#REF!`
//! for a reference that leaves the sheet).

use wasm_bindgen::prelude::wasm_bindgen;

use crate::calc::{
    area, lex_token, parse_a1, read_brackets, rewrite_own_sheet_axis, same_name, sheet_name_key,
    translate_relative_refs, write_ast, write_ast_with_names, write_table_ref, AreaEnd, AreaRef,
    Ast, Axis, AxisChange, CellRef, Func, NodeVisit, TableSpelling, Tok, WrittenNames, LAMBDA_CALL,
};
use crate::cell_move::{move_cell_refs, CellMove};
use crate::sheet_handle::SheetHandle;
use crate::store::names::NameTable;
use crate::types::FormulaError;

/// Move the relative references of a copied formula by the distance from
/// its source cell to its target cell. Absolute parts stay; a reference
/// moved off the sheet becomes `#REF!`.
#[wasm_bindgen(
    js_name = translateFormula,
    return_description = "The formula with its relative references moved; the text unchanged when it can't be read as a formula."
)]
#[expect(
    unreachable_pub,
    reason = "wasm_bindgen exports need `pub`; re-exporting from the crate root instead grew these four exports by 157 B of code"
)]
pub fn translate_formula(
    #[wasm_bindgen(param_description = "Formula text of the source cell.")] source: &str,
    #[wasm_bindgen(
        param_description = "Rows from the source cell to the target cell; negative moves up."
    )]
    row_delta: i32,
    #[wasm_bindgen(
        param_description = "Columns from the source cell to the target cell; negative moves left."
    )]
    col_delta: i32,
) -> String {
    rewrite_references(source, |reference, _| {
        translate_relative_refs(reference, i64::from(row_delta), i64::from(col_delta));
    })
}

/// Adjust a formula whose row a sort moves by `row_delta`, as Excel does: the
/// relative row parts of references without a sheet name move with the row,
/// so a reference to the same row stays on that row. Absolute parts, columns
/// and references with a sheet name, also of the formula's own sheet, stay.
pub(crate) fn sort_formula(source: &str, row_delta: i32) -> String {
    rewrite_references(source, |reference, qualified| {
        if !qualified {
            translate_relative_refs(reference, i64::from(row_delta), 0);
        }
    })
}

/// Follow `delta` rows or columns inserted (positive) or deleted (negative)
/// at `at` on the formula's own sheet. A range loses its deleted rows or
/// columns and becomes `#REF!` only when none are left.
#[wasm_bindgen(
    js_name = shiftFormulaAxis,
    return_description = "The formula with its references adjusted; the text unchanged when it can't be read as a formula."
)]
#[expect(
    unreachable_pub,
    reason = "wasm_bindgen exports need `pub`; re-exporting from the crate root instead grew these four exports by 157 B of code"
)]
pub fn shift_formula_axis(
    #[wasm_bindgen(param_description = "Formula text on the edited sheet.")] source: &str,
    #[wasm_bindgen(param_description = "`true` when columns change, `false` for rows.")]
    columns: bool,
    #[wasm_bindgen(
        param_description = "Zero-based index where the rows or columns are inserted or deleted."
    )]
    at: u32,
    #[wasm_bindgen(
        param_description = "Rows or columns inserted (positive) or deleted (negative)."
    )]
    delta: i32,
) -> String {
    let change = AxisChange::Shift {
        at,
        delta: i64::from(delta),
    };
    rewrite_own_sheet(source, columns, change)
}

/// Follow `count` rows or columns moved from `from` to `to` on the formula's
/// own sheet; `to` is the first index of the moved block after the move.
#[wasm_bindgen(
    js_name = moveFormulaAxis,
    return_description = "The formula with its references adjusted; the text unchanged when it can't be read as a formula."
)]
#[expect(
    unreachable_pub,
    reason = "wasm_bindgen exports need `pub`; re-exporting from the crate root instead grew these four exports by 157 B of code"
)]
pub fn move_formula_axis(
    #[wasm_bindgen(param_description = "Formula text on the edited sheet.")] source: &str,
    #[wasm_bindgen(param_description = "`true` when columns move, `false` for rows.")]
    columns: bool,
    #[wasm_bindgen(
        param_description = "Zero-based index of the first moved row or column before the move."
    )]
    from: u32,
    #[wasm_bindgen(param_description = "Number of rows or columns moved.")] count: u32,
    #[wasm_bindgen(
        param_description = "Zero-based index of the first moved row or column after the move."
    )]
    to: u32,
) -> String {
    rewrite_own_sheet(source, columns, AxisChange::Move { from, count, to })
}

/// Follow a block of cells cut and pasted on the formula's own sheet, as
/// Excel's Cut and Paste moves the references of a formula: a reference to a
/// moved cell follows it, one to a cell the block lands on becomes `#REF!`.
/// A conditional-format rule that moves with the block uses it.
#[wasm_bindgen(
    js_name = moveFormulaCells,
    return_description = "The formula with its references adjusted; the text unchanged when it can't be read as a formula."
)]
#[expect(
    unreachable_pub,
    reason = "wasm_bindgen exports need `pub`; re-exporting from the crate root instead grew these four exports by 157 B of code"
)]
#[expect(
    clippy::too_many_arguments,
    reason = "a WebAssembly export: JavaScript passes the block as numbers, without building an object per call"
)]
pub fn move_formula_cells(
    #[wasm_bindgen(param_description = "Formula text on the sheet of the moved block.")]
    source: &str,
    #[wasm_bindgen(param_description = "Zero-based first row of the block before the move.")]
    row: u32,
    #[wasm_bindgen(param_description = "Zero-based first column of the block before the move.")]
    column: u32,
    #[wasm_bindgen(param_description = "Rows in the block.")] rows: u32,
    #[wasm_bindgen(param_description = "Columns in the block.")] columns: u32,
    #[wasm_bindgen(param_description = "Zero-based first row of the block after the move.")]
    to_row: u32,
    #[wasm_bindgen(param_description = "Zero-based first column of the block after the move.")]
    to_col: u32,
    #[wasm_bindgen(
        param_description = "`true` for Excel's Insert or Delete with Shift cells: references follow the rule of inserted and deleted cells."
    )]
    shift: bool,
) -> String {
    let edit = CellMove::on_own_sheet((row, column), (rows, columns), (to_row, to_col), shift);
    rewrite_references(source, |reference, qualified| {
        if !qualified {
            move_cell_refs(reference, SheetHandle::from_raw(0), &edit);
        }
    })
}

/// A structural edit moves cells, so absolute and relative parts both follow
/// it. A reference qualified by a sheet name is left to that sheet's edit.
fn rewrite_own_sheet(source: &str, columns: bool, change: AxisChange) -> String {
    let axis = if columns { Axis::Col } else { Axis::Row };
    rewrite_references(source, |reference, qualified| {
        if !qualified {
            rewrite_own_sheet_axis(reference, axis, change);
        }
    })
}

/// Rename a table or a table column in the structured references of a
/// formula, as Excel updates formulas when a table or a column is renamed.
/// An empty `column` renames table `table` to `to`; otherwise column
/// `column` of `table` becomes `to`, where an empty `table` means
/// references without a table name. Names match without case.
#[wasm_bindgen(
    js_name = renameStructuredReference,
    return_description = "The formula with the matching structured references renamed; the text unchanged when it can't be read as a formula."
)]
#[expect(
    unreachable_pub,
    reason = "wasm_bindgen exports need `pub`; re-exporting from the crate root instead grew these four exports by 157 B of code"
)]
pub fn rename_structured_reference(
    #[wasm_bindgen(param_description = "Formula text.")] source: &str,
    #[wasm_bindgen(
        param_description = "Table whose references change; empty, with a `column`, means references without a table name."
    )]
    table: &str,
    #[wasm_bindgen(param_description = "Column to rename; empty renames the table itself.")]
    column: &str,
    #[wasm_bindgen(param_description = "The new table or column name.")] to: &str,
) -> String {
    let Some(lexemes) = lex(source) else {
        return source.to_owned();
    };

    let mut out = String::with_capacity(source.len());
    let mut copied = 0;
    for (index, lexeme) in lexemes.iter().enumerate() {
        let renamed = if column.is_empty() {
            names_table(&lexemes, index, table).then(|| to.to_owned())
        } else {
            renamed_column(&lexemes, index, table, (column, to))
        };
        if let Some(text) = renamed {
            out.push_str(&source[copied..lexeme.start]);
            out.push_str(&text);
            copied = lexeme.end;
        }
    }

    out.push_str(&source[copied..]);
    out
}

/// Whether lexeme `index` is the name of `table`: before brackets, or alone,
/// where it reads the whole table. A function, a sheet and a name after a
/// sheet are none.
fn names_table(lexemes: &[Lexeme<'_>], index: usize, table: &str) -> bool {
    let follows_sheet = index
        .checked_sub(1)
        .is_some_and(|before| lexemes[before].tok == Tok::Bang);
    let is_call_or_sheet = matches!(
        lexemes.get(index + 1).map(|next| &next.tok),
        Some(Tok::LParen | Tok::Bang)
    );
    !follows_sheet
        && !is_call_or_sheet
        && matches!(&lexemes[index].tok, Tok::Ident(name, false) if same_name(name, table))
}

/// The brackets at lexeme `index` with the column `from` written as `to`,
/// when they belong to `table` (empty for brackets without a table name) and
/// name that column.
fn renamed_column(
    lexemes: &[Lexeme<'_>],
    index: usize,
    table: &str,
    (from, to): (&str, &str),
) -> Option<String> {
    let Tok::Structured(text) = &lexemes[index].tok else {
        return None;
    };
    let owner = match index.checked_sub(1).map(|before| &lexemes[before].tok) {
        Some(Tok::Ident(name, _)) => name.as_ref(),
        _ => "",
    };
    if !same_name(owner, table) {
        return None;
    }

    let brackets = read_brackets(text, TableSpelling::Typed).ok()?;
    let mut is_renamed = false;
    let columns = brackets.columns.as_ref().try_map(|name| {
        if same_name(name, from) {
            is_renamed = true;
            return Some(to);
        }
        Some(name.as_ref())
    })?;
    is_renamed.then(|| {
        let mut renamed = String::with_capacity(text.len() + to.len());
        write_table_ref(
            None,
            brackets.rows,
            columns,
            TableSpelling::Typed,
            &mut renamed,
        );
        renamed
    })
}

/// Replace each reference of a formula that names sheet `sheet` with
/// `#REF!`, as Excel does to a formula when a sheet it reads is deleted. A
/// cell, range or spill reference and a name scoped to the sheet go whole,
/// with the sheet name, which is how the engine writes a deleted reference.
/// A 3-D reference names a span of sheets and stays, and so does a
/// reference into another workbook. Sheet names match without case.
#[wasm_bindgen(
    js_name = removeFormulaSheet,
    return_description = "The formula with the references to the sheet replaced; the text unchanged when it can't be read as a formula."
)]
#[expect(
    unreachable_pub,
    reason = "wasm_bindgen exports need `pub`; re-exporting from the crate root instead grew these four exports by 157 B of code"
)]
pub fn remove_formula_sheet(
    #[wasm_bindgen(param_description = "Formula text.")] source: &str,
    #[wasm_bindgen(param_description = "Name of the deleted sheet.")] sheet: &str,
) -> String {
    let Some(lexemes) = lex(source) else {
        return source.to_owned();
    };
    let deleted = sheet_name_key(sheet);

    let mut out = String::with_capacity(source.len());
    let mut copied = 0;
    for reference in references(&lexemes) {
        // A reference to a sheet starts with that sheet's name and a `!`.
        let first = lexemes.partition_point(|lexeme| lexeme.start < reference.start);
        let qualifier = (
            lexemes.get(first).map(|lexeme| &lexeme.tok),
            lexemes.get(first + 1).map(|lexeme| &lexeme.tok),
        );
        if matches!(qualifier, (Some(Tok::Ident(name, _)), Some(Tok::Bang)) if sheet_name_key(name) == deleted)
        {
            out.push_str(&source[copied..reference.start]);
            out.push_str(FormulaError::Ref.shown_text());
            copied = reference.end;
        }
    }

    out.push_str(&source[copied..]);
    out
}

/// Tokens past half the source length that the first token buffer holds.
const TOKEN_SLACK: usize = 4;

/// Tokens per reference in a typical formula, for the first reference buffer:
/// a reference and the operator or separator around it.
const TOKENS_PER_REFERENCE: usize = 4;

/// One token of the source and its byte span.
struct Lexeme<'a> {
    tok: Tok<'a>,
    start: usize,
    end: usize,
}

/// One reference in the source text, as the parser reads it: a cell, range
/// or 3-D reference, a table reference, `#REF!`, or a name.
struct Reference {
    /// The cell, spill (`A1#`) or range of a cell, range or 3-D reference,
    /// without its sheet qualifier. A table reference, `#REF!` and a name
    /// have none.
    ast: Option<Ast>,
    qualified: bool,
    /// Set for a name, which only [`write_references`] pairs with a node.
    name: Option<NameText>,
    /// Byte offset of the reference, with its sheet or workbook qualifier.
    start: usize,
    /// Byte offset of the coordinates.
    coordinates_start: usize,
    end: usize,
}

/// How a name stands in formula text.
#[derive(Clone, Copy, PartialEq)]
enum NameText {
    /// After a sheet or a workbook: `Sheet2!Rate`, `Budget.xlsx!Total`.
    Qualified,
    /// Alone: a defined name, a table's name or a LET or LAMBDA name.
    Bare,
}

impl Reference {
    /// A table reference or `#REF!` from lexeme `first` to lexeme `last`.
    const fn whole(lexemes: &[Lexeme<'_>], first: usize, last: usize) -> Self {
        Self {
            ast: None,
            qualified: false,
            name: None,
            start: lexemes[first].start,
            coordinates_start: lexemes[first].start,
            end: lexemes[last].end,
        }
    }

    /// A qualified name from lexeme `first` to the name at lexeme `last`.
    fn name(lexemes: &[Lexeme<'_>], first: usize, last: usize) -> Self {
        Self {
            name: Some(NameText::Qualified),
            ..Self::whole(lexemes, first, last)
        }
    }

    /// Whether the text ends with the spill suffix `#`.
    const fn spills(&self) -> bool {
        matches!(self.ast, Some(Ast::Func(Func::AnchorArray, ..)))
    }
}

/// Rewrite each reference through `rewrite` and replace the text of the
/// ones that change. A source that does not lex is not a formula the engine
/// accepts, so it is returned unchanged.
fn rewrite_references(source: &str, mut rewrite: impl FnMut(&mut Ast, bool)) -> String {
    let Some(lexemes) = lex(source) else {
        return source.to_owned();
    };

    let mut out = String::with_capacity(source.len());
    let mut copied = 0;
    for reference in references(&lexemes) {
        let Some(original) = &reference.ast else {
            continue;
        };
        let mut rewritten = original.clone();
        rewrite(&mut rewritten, reference.qualified);
        if rewritten == *original {
            continue;
        }

        // A deleted reference loses its sheet name and spill suffix too:
        // `Sheet2!A1#` becomes `#REF!`, which is how the engine writes it.
        let replaced_from = if is_deleted(&rewritten) {
            rewritten = Ast::InvalidRef;
            reference.start
        } else {
            reference.coordinates_start
        };
        out.push_str(&source[copied..replaced_from]);
        write_ast(&rewritten, &mut out);
        copied = reference.end;
    }

    out.push_str(&source[copied..]);
    out
}

/// `source` with each reference written again from `ast`, its parse after a
/// rewrite of the references. A reference is a cell, range, 3-D or table
/// reference, or `#REF!`. Only a reference whose text differs from what the
/// tree writes is replaced, in Excel's spelling; the operators, spacing and
/// parentheses stay as written.
///
/// The references of the tree and of the text are paired in source order.
/// When the counts differ, they cannot be paired, and the whole formula is
/// written from the tree. Out of line: every reader of formula text calls it.
#[inline(never)]
pub(crate) fn write_references(source: &str, ast: &Ast, names: &WrittenNames<'_>) -> String {
    // A qualified name pairs with its node when the name table tells the
    // bound ones apart, or when the tree holds none bound; else names stay
    // as written and only references pair.
    let mut pairing = NamePairing {
        qualified: names.names.is_some() || !has_defined_name(ast),
        bare: false,
        table: names.names,
    };
    let mut spans: Vec<Reference> =
        lex(source).map_or_else(Vec::new, |lexemes| references(&lexemes));
    // A table's name alone is a reference in the tree, `#REF!` once the table
    // is gone, but a plain name in the text. Then the plain names of both are
    // paired too.
    let mut nodes = 0;
    for_each_reference(ast, pairing, &mut |_| nodes += 1);
    pairing.bare = nodes != spans.iter().filter(|span| pairing.takes_text(span)).count();
    spans.retain(|span| pairing.takes_text(span));
    let mut out = String::with_capacity(source.len());
    let mut copied = 0;
    let mut count = 0;
    for_each_reference(ast, pairing, &mut |node| {
        let Some(span) = spans.get(count) else {
            count += 1;
            return;
        };
        count += 1;
        if pairing.stays_as_written(node) {
            return;
        }
        let kept = out.len();
        out.push_str(&source[copied..span.start]);
        let written = out.len();
        write_ast_with_names(node, &mut out, names);

        // A deleted spill anchor writes as `#REF!`, without the suffix.
        if span.spills() && !matches!(node, Ast::InvalidRef) {
            out.push('#');
        }
        if out[written..] == source[span.start..span.end] {
            out.truncate(kept);
        } else {
            copied = span.end;
        }
    });

    debug_assert_eq!(count, spans.len(), "references of {source}");
    if count != spans.len() {
        out.clear();
        if source.starts_with('=') {
            out.push('=');
        }
        write_ast_with_names(ast, &mut out, names);
        return out;
    }
    out.push_str(&source[copied..]);
    out
}

/// Whether `ast` holds a defined name bound to the name table.
fn has_defined_name(ast: &Ast) -> bool {
    matches!(ast, Ast::DefinedName(..)) || ast.any_child(&mut has_defined_name)
}

/// Which names of a formula's text and tree [`write_references`] pairs.
#[derive(Clone, Copy)]
struct NamePairing<'n> {
    qualified: bool,
    bare: bool,
    table: Option<&'n NameTable>,
}

impl NamePairing<'_> {
    /// Whether the text of `node` is right whatever the tree says. A bound
    /// name of another workbook stays as written; a sheet-qualified one
    /// writes its sheet's name now, and an unbound one (in a defined name's
    /// formula) writes its text, which a sheet rename may have changed.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node is no name"
    )]
    fn stays_as_written(self, node: &Ast) -> bool {
        match node {
            Ast::DefinedName(id, _) => !self
                .table
                .is_some_and(|names| names.is_sheet_qualified(*id)),
            Ast::Name(name) => !name.contains('!'),
            Ast::LetName { .. } | Ast::Parameter { .. } => true,
            _ => false,
        }
    }

    /// Whether `span` of the text is paired.
    const fn takes_text(self, span: &Reference) -> bool {
        match span.name {
            None => true,
            Some(NameText::Qualified) => self.qualified,
            Some(NameText::Bare) => self.bare,
        }
    }

    /// Whether `node` is a name that is paired.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node is no name"
    )]
    fn takes(self, node: &Ast) -> bool {
        let is_qualified = match node {
            Ast::Name(name) => name.contains('!'),
            Ast::DefinedName(id, _) => self
                .table
                .is_some_and(|names| names.is_written_qualified(*id)),
            Ast::LetName { .. } | Ast::Parameter { .. } => false,
            _ => return false,
        };
        if is_qualified {
            self.qualified
        } else {
            self.bare
        }
    }
}

/// Visit each reference of `ast` in source order: the nodes that
/// [`references`] finds in the text, and the names that `pairing` takes.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node is walked through its children"
)]
fn for_each_reference(ast: &Ast, pairing: NamePairing<'_>, visit: &mut NodeVisit<'_>) {
    match ast {
        Ast::Cell(..)
        | Ast::SheetCell(..)
        | Ast::AbsCell(..)
        | Ast::Range(..)
        | Ast::SheetRange(..)
        | Ast::AbsRange(..)
        | Ast::SheetSpan(_)
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::InvalidRef
        | Ast::Func(Func::TrimRef(_), ..) => visit(ast),
        name if pairing.takes(name) => visit(name),
        // The text declares the parameters before the body.
        Ast::Lambda(definition) => {
            for parameter in &definition.parameters {
                for_each_reference(parameter, pairing, visit);
            }
            for_each_reference(&definition.body, pairing, visit);
        }
        // `TAX(A1)`, a call of a defined name, starts with a function's name
        // in the text.
        Ast::UnknownFunc(call)
            if call.name == LAMBDA_CALL
                && matches!(call.args.first(), Some(Ast::DefinedName(..))) =>
        {
            for argument in call.args.iter().skip(1) {
                for_each_reference(argument, pairing, visit);
            }
        }
        _ => {
            ast.any_child(&mut |child| {
                for_each_reference(child, pairing, visit);
                false
            });
        }
    }
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node is not a deleted reference"
)]
fn is_deleted(reference: &Ast) -> bool {
    match reference {
        Ast::InvalidRef => true,
        Ast::Func(Func::AnchorArray | Func::TrimRef(_), inner, _) => {
            matches!(inner.as_ref(), [Ast::InvalidRef])
        }
        _ => false,
    }
}

fn lex(source: &str) -> Option<Vec<Lexeme<'_>>> {
    // A token is about two bytes of a formula on average, so one
    // allocation holds the tokens of most formulas.
    let mut lexemes: Vec<Lexeme<'_>> = Vec::with_capacity(source.len().div_euclid(2) + TOKEN_SLACK);
    let mut index = 0;
    while index < source.len() {
        let start = index;
        let previous = lexemes.last().map(|lexeme| &lexeme.tok);
        if let Some(tok) = lex_token(source, &mut index, previous).ok()? {
            lexemes.push(Lexeme {
                tok,
                start,
                end: index,
            });
        }
    }
    Some(lexemes)
}

/// The references in source order; [`reference_lead`] reads the shape at
/// each lexeme outside an array constant, which holds values only.
fn references(lexemes: &[Lexeme<'_>]) -> Vec<Reference> {
    let mut found = Vec::with_capacity(lexemes.len().div_euclid(TOKENS_PER_REFERENCE) + 1);
    let mut open_arrays = 0usize;
    let mut index = 0;
    while index < lexemes.len() {
        let in_array = open_arrays > 0;
        index = match (&lexemes[index].tok, in_array) {
            (Tok::LBrace, _) => {
                open_arrays += 1;
                index + 1
            }
            (Tok::RBrace, _) => {
                open_arrays = open_arrays.saturating_sub(1);
                index + 1
            }
            (_, true) => index + 1,
            (_, false) => {
                let lead = reference_lead(lexemes, index);
                if let Some(reference) = lead.reference {
                    found.push(reference);
                }
                lead.next
            }
        };
    }
    found
}

/// What starts at a lexeme outside an array constant, as [`references`]
/// reads it: the reference that starts there, if any, and where reading
/// resumes.
struct Lead {
    /// The reference that starts here, if any.
    reference: Option<Reference>,
    /// The lexeme after the reference, or where reading resumes without one.
    next: usize,
}

impl Lead {
    /// No reference starts here; reading resumes at the lexeme `next`.
    const fn skip(next: usize) -> Self {
        Self {
            reference: None,
            next,
        }
    }

    /// `reference` starts here, and `next` is the lexeme after it.
    const fn found(reference: Reference, next: usize) -> Self {
        Self {
            reference: Some(reference),
            next,
        }
    }
}

/// What starts at lexeme `index`. The shapes follow the parser: a name
/// before `(` is a function, before `[` a table, and before `!` (or as
/// `First:Last!`) a sheet qualifier of the reference after it; a `[...]`
/// before `Sheet!` names another workbook, and any other one is a table
/// reference.
fn reference_lead(lexemes: &[Lexeme<'_>], index: usize) -> Lead {
    let tok = |index: usize| lexemes.get(index).map(|lexeme| &lexeme.tok);
    match (tok(index), tok(index + 1)) {
        (Some(Tok::Ident(..)), Some(Tok::Structured(_))) => {
            Lead::found(Reference::whole(lexemes, index, index + 1), index + 2)
        }
        // `[Budget.xlsx]!Total`: a defined name of another workbook.
        (Some(Tok::Structured(_)), Some(Tok::Bang)) => {
            if matches!(tok(index + 2), Some(Tok::Ident(_, false))) {
                Lead::found(Reference::name(lexemes, index, index + 2), index + 3)
            } else {
                Lead::skip(index + 2)
            }
        }
        // `[Budget.xlsx]Annual!Total`: a sheet-scoped name of another workbook.
        (Some(Tok::Structured(_)), Some(Tok::Ident(_, false)))
            if tok(index + 2) == Some(&Tok::Bang) && names_name_at(lexemes, index + 3) =>
        {
            Lead::found(Reference::name(lexemes, index, index + 3), index + 4)
        }
        (Some(Tok::Structured(_)), Some(Tok::Ident(_, false)))
            if tok(index + 2) == Some(&Tok::Bang) =>
        {
            coordinates_lead(lexemes, index, index + 3, true)
        }
        (Some(Tok::Error(FormulaError::Ref) | Tok::Structured(_)), _) => {
            Lead::found(Reference::whole(lexemes, index, index), index + 1)
        }
        (Some(Tok::Ident(..)), Some(Tok::LParen)) => Lead::skip(index + 2),
        // `Sheet2!Rate`: a name scoped to a sheet, or `Budget.xlsx!Total`.
        (Some(Tok::Ident(..)), Some(Tok::Bang)) if names_name_at(lexemes, index + 2) => {
            Lead::found(Reference::name(lexemes, index, index + 2), index + 3)
        }
        (Some(Tok::Ident(..)), Some(Tok::Bang)) => {
            coordinates_lead(lexemes, index, index + 2, true)
        }
        // `Jan:Mar!A1`; a cell such as `A1` names no sheet, so `A1:Mar!A1`
        // is the range operator between two references.
        (Some(Tok::Ident(first, quoted)), Some(Tok::Colon))
            if (*quoted || parse_a1(first).is_none())
                && matches!(
                    (tok(index + 2), tok(index + 3)),
                    (Some(Tok::Ident(..)), Some(Tok::Bang))
                ) =>
        {
            coordinates_lead(lexemes, index, index + 4, true)
        }
        (Some(Tok::Ident(name, _)), _) => {
            let lead = coordinates_lead(lexemes, index, index, false);
            let is_value = name.eq_ignore_ascii_case("TRUE") || name.eq_ignore_ascii_case("FALSE");
            if lead.reference.is_some() || is_value {
                return lead;
            }
            let bare = Reference {
                name: Some(NameText::Bare),
                ..Reference::whole(lexemes, index, index)
            };
            Lead::found(bare, index + 1)
        }
        (Some(Tok::Num(_)), Some(Tok::Colon | Tok::TrimColon(_))) => {
            coordinates_lead(lexemes, index, index, false)
        }
        _ => Lead::skip(index + 1),
    }
}

/// The cell, spill or range reference that starts at lexeme `start`, with
/// its coordinates at lexeme `coordinates` after a sheet qualifier when
/// `qualified`. Without one there, reading resumes at `coordinates`, or
/// after `start` when they are the same lexeme.
fn coordinates_lead(
    lexemes: &[Lexeme<'_>],
    start: usize,
    coordinates: usize,
    qualified: bool,
) -> Lead {
    match reference_at(lexemes, coordinates, qualified) {
        Some((ast, next)) => Lead::found(
            Reference {
                ast: Some(ast),
                qualified,
                name: None,
                start: lexemes[start].start,
                coordinates_start: lexemes[coordinates].start,
                end: lexemes[next - 1].end,
            },
            next,
        ),
        None => Lead::skip(coordinates.max(start + 1)),
    }
}

/// The cell, spill, range or trim reference that starts at lexeme `index`,
/// after a sheet qualifier when `qualified`, and the index of the lexeme
/// after it.
fn reference_at(lexemes: &[Lexeme<'_>], index: usize, qualified: bool) -> Option<(Ast, usize)> {
    let tok = |index: usize| lexemes.get(index).map(|lexeme| &lexeme.tok);
    let start = AreaEnd::of(tok(index)?)?;

    if let Some(range) = written_range_at(lexemes, index, start, qualified) {
        return Some(range);
    }

    let AreaEnd::Cell(CellRef { row, column, flags }) = start else {
        return None;
    };
    let cell = Ast::Cell(row, column, flags);
    if tok(index + 1) == Some(&Tok::Hash) {
        return Some((Ast::call(Func::AnchorArray, (vec![cell]).into()), index + 2));
    }
    Some((cell, index + 1))
}

/// The written range whose first end `start` is lexeme `index`, as the
/// parser reads one: `:` and an end that forms a range with it and that no
/// `(`, `!` or `[` follows, or after a `qualified` start the sheet named
/// again before the end (`Sheet1!A1:Sheet1!B2`); or a trim operator and an
/// end (`A1:.B9`). `None` when `:` is the range operator after a cell.
fn written_range_at(
    lexemes: &[Lexeme<'_>],
    index: usize,
    start: AreaEnd,
    qualified: bool,
) -> Option<(Ast, usize)> {
    let tok = |index: usize| lexemes.get(index).map(|lexeme| &lexeme.tok);
    let edges = match tok(index + 1) {
        Some(Tok::Colon) => None,
        Some(Tok::TrimColon(edges)) => Some(*edges),
        _ => return None,
    };
    let mut end_index = index + 2;
    let names_sheet = matches!(
        (tok(end_index), tok(end_index + 1)),
        (Some(Tok::Ident(..)), Some(Tok::Bang))
    );
    if qualified && names_sheet && edges.is_none() {
        end_index += 2;
    } else if matches!(
        tok(end_index + 1),
        Some(Tok::LParen | Tok::Bang | Tok::Structured(_))
    ) {
        return None;
    } else {
        // A cell, column or row ends the range.
    }
    let end = AreaEnd::of(tok(end_index)?)?;
    let AreaRef {
        first_row: r0,
        first_column: c0,
        last_row: r1,
        last_column: c1,
        flags,
    } = area(start, end)?;
    let range = Ast::Range(r0, c0, r1, c1, flags);
    let reference = match edges {
        Some(trim) => Ast::call(Func::TrimRef(trim), Box::new([range])),
        None => range,
    };
    Some((reference, end_index + 1))
}

/// Whether lexeme `at` is a name after a `!`, as the parser reads it: no
/// cell, and no column before `:`.
fn names_name_at(lexemes: &[Lexeme<'_>], at: usize) -> bool {
    let tok = |index: usize| lexemes.get(index).map(|lexeme| &lexeme.tok);
    matches!(tok(at), Some(Tok::Ident(name, false)) if parse_a1(name).is_none())
        && tok(at + 1) != Some(&Tok::Colon)
}
