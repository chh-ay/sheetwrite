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
    area, inserted_or_removed, lex_token, lines_of, parse_a1, rewrite_axis, sheet_name_key,
    sheet_name_needs_quotes, translate_relative_refs, write_ast, write_ast_with_names, AreaEnd,
    AreaRef, Ast, AxisEdit, CellRef, Func, NodeVisit, Tok, WrittenNames,
};
use crate::cell_move::{
    area_at, area_between, move_cell_refs, shifted_cells, BlockAt, CellMove, Fate,
};
use crate::sheet_handle::SheetHandle;
use crate::store::names::NameTable;
use crate::types::FormulaError;
use sheetwrite_base::{Axis, Carried, Cut, LineMove, LineShift, Lines, Shift};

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
    rewrite_references(source, |reference, on_sheet| {
        if on_sheet == OnSheet::OfFormula {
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
    let Some(lines) = lines_of(columns, at, delta.unsigned_abs()) else {
        return source.to_owned();
    };
    rewrite_own_sheet(source, inserted_or_removed(lines, delta > 0))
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
    let Some(moved) = lines_of(columns, from, count).and_then(|lines| LineMove::new(lines, to))
    else {
        return source.to_owned();
    };
    rewrite_own_sheet(source, LineShift::Move(moved))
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
    let own_sheet = SheetHandle::from_raw(0);
    let at = |row, column| BlockAt {
        sheet: own_sheet,
        row,
        column,
    };
    let Some(edit) = CellMove::new(at(row, column), at(to_row, to_col), (rows, columns), shift)
    else {
        return source.to_owned();
    };
    rewrite_references(source, |reference, on_sheet| {
        if on_sheet == OnSheet::OfFormula {
            move_cell_refs(reference, own_sheet, &edit);
        }
    })
}

/// Where a range that the host keeps itself, such as a chart's source, is after
/// a block of cells moves: by the rule of the references in formulas.
#[wasm_bindgen(
    js_name = rangeAfterCellMove,
    return_description = "Sheet, first row, first column, last row and last column after the move; empty when all cells of the range were deleted or pasted over; `undefined` when the range keeps its place."
)]
#[expect(
    unreachable_pub,
    reason = "wasm_bindgen exports need `pub`; re-exporting from the crate root instead grew these four exports by 157 B of code"
)]
pub fn range_after_cell_move(
    #[wasm_bindgen(
        param_description = "Sheet (0 for the sheet of the block, 1 for another one it moves to), first row, first column, last row and last column."
    )]
    range: &[u32],
    #[wasm_bindgen(
        param_description = "First row, first column, rows and columns of the block, then the sheet, row and column it moves to."
    )]
    block: &[u32],
    #[wasm_bindgen(param_description = "`true` for Excel's Insert or Delete with Shift cells.")]
    shift: bool,
) -> Option<Vec<u32>> {
    let (
        &[sheet, first_row, first_col, last_row, last_col],
        &[row, column, rows, columns, to_sheet, to_row, to_col],
    ) = (range, block)
    else {
        return None;
    };
    let at = |sheet, row, column| BlockAt {
        sheet: SheetHandle::from_raw(sheet),
        row,
        column,
    };
    let edit = CellMove::new(
        at(0, row, column),
        at(to_sheet, to_row, to_col),
        (rows, columns),
        shift,
    )?;
    let area = area_between((first_row, first_col), (last_row, last_col))?;
    match edit.fate(SheetHandle::from_raw(sheet), area) {
        Fate::Kept => None,
        Fate::Lost => Some(Vec::new()),
        Fate::Moved(after_sheet, after) => Some(vec![
            after_sheet.raw(),
            after.first().row.index(),
            after.first().col.index(),
            after.last().row.index(),
            after.last().col.index(),
        ]),
    }
}

/// Follow an edit of one sheet in every reference to that sheet, as the
/// formulas in cells do. For a formula text that is kept outside the cells: in
/// an undo step, a rule or a name. References to other sheets stay.
#[wasm_bindgen(
    js_name = formulaAfterEdit,
    return_description = "The formula with its references adjusted; the text unchanged when it can't be read as a formula."
)]
#[expect(
    unreachable_pub,
    reason = "wasm_bindgen exports need `pub`; re-exporting from the crate root instead grew these four exports by 157 B of code"
)]
pub fn formula_after_edit(
    #[wasm_bindgen(param_description = "Formula text.")] source: &str,
    #[wasm_bindgen(param_description = "Name of the edited sheet.")] edited_sheet: &str,
    #[wasm_bindgen(param_description = "`true` when the formula is on the edited sheet.")]
    on_edited_sheet: bool,
    #[wasm_bindgen(
        param_description = "The edit, zero-based. Rows: `[0, first, count]` inserted, `[1, first, count]` deleted, `[2, first, count, to]` moved, where `to` is the first of them afterwards. Columns: the same with 3, 4 and 5. Cells: `[6, row, column, rows, columns, toRow, toColumn]` cut and pasted, and with 7 for Insert or Delete with Shift cells."
    )]
    edit: &[u32],
) -> String {
    let Some(shift) = shift_from(edit) else {
        return source.to_owned();
    };

    let edited_key = sheet_name_key(edited_sheet);

    rewrite_references(source, |reference, on_sheet| {
        let follows = match on_sheet {
            OnSheet::OfFormula => on_edited_sheet,
            OnSheet::Named(name) => sheet_name_key(name) == edited_key,
            OnSheet::Elsewhere => false,
        };

        if follows {
            follow_shift(reference, shift);
        }
    })
}

/// The edit that [`formula_after_edit`] gets as numbers; `None` for lines or
/// cells that can't exist.
fn shift_from(edit: &[u32]) -> Option<Shift> {
    match *edit {
        [kind @ 0..=5, first, count, ref landing @ ..] => {
            let axis = if kind < 3 { Axis::Row } else { Axis::Column };

            let lines = Lines::new(axis, first, count)?;
            let shift = match (kind % 3, landing) {
                (0, []) => LineShift::Insert(lines),
                (1, []) => LineShift::Remove(lines),
                (2, &[to]) => LineShift::Move(LineMove::new(lines, to)?),
                _ => return None,
            };

            Some(Shift::Lines(shift))
        }
        [kind @ 6..=7, row, column, rows, columns, to_row, to_column] => {
            let source = area_at((row, column), (rows, columns))?;
            let landing = area_at((to_row, to_column), (rows, columns))?.first();

            if kind == 7 {
                shifted_cells(source, landing)
            } else {
                Cut::new(source, landing).map(Shift::Cut)
            }
        }
        _ => None,
    }
}

/// Follows `shift` in a cell or range, also inside `A1#`.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node is walked through its children"
)]
fn follow_shift(node: &mut Ast, shift: Shift) -> bool {
    let area = match node {
        Ast::Cell(row, column, _) => area_between((*row, *column), (*row, *column)),
        Ast::Range(r0, c0, r1, c1, _) => area_between((*r0, *c0), (*r1, *c1)),
        _ => return node.fold_children_mut(&mut |child| follow_shift(child, shift)),
    };

    let after = match area.map(|before| shift.carry(before)) {
        None | Some(Carried::Same) => return false,
        Some(Carried::Gone) => {
            *node = Ast::InvalidRef;
            return true;
        }
        Some(Carried::At(after)) => after,
    };

    let (first, last) = (after.first(), after.last());

    match node {
        Ast::Cell(row, column, _) => (*row, *column) = (first.row.index(), first.col.index()),
        Ast::Range(r0, c0, r1, c1, _) => {
            (*r0, *c0) = (first.row.index(), first.col.index());
            (*r1, *c1) = (last.row.index(), last.col.index());
        }
        _ => return false,
    }

    true
}

/// A structural edit moves cells, so absolute and relative parts both follow
/// it. A reference qualified by a sheet name is left to that sheet's edit.
fn rewrite_own_sheet(source: &str, shift: LineShift) -> String {
    let own_sheet = SheetHandle::from_raw(0);
    let edit = AxisEdit {
        shift,
        formula_sheet: own_sheet,
        edited_sheet: own_sheet,
    };
    rewrite_references(source, |reference, on_sheet| {
        if on_sheet == OnSheet::OfFormula {
            rewrite_axis(reference, edit);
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
        let Tok::Structured(raw) = &lexeme.tok else {
            continue;
        };
        let owner = index.checked_sub(1).map(|owner| &lexemes[owner]);
        let owner_name = match owner.map(|before| &before.tok) {
            Some(Tok::Ident(name, _)) => name.as_ref(),
            _ => "",
        };
        if !same_name(owner_name, table) {
            continue;
        }

        let span = if column.is_empty() {
            owner
                .filter(|_| !owner_name.is_empty())
                .map(|before| before.start..before.end)
        } else {
            let columns = column_span(raw);
            same_name(&raw[columns.clone()], column)
                .then(|| lexeme.start + columns.start..lexeme.start + columns.end)
        };
        if let Some(replaced) = span {
            out.push_str(&source[copied..replaced.start]);
            out.push_str(to);
            copied = replaced.end;
        }
    }

    out.push_str(&source[copied..]);
    out
}

/// Write the new name of a renamed sheet in each reference and qualified name
/// of a formula, also at either end of a 3-D reference. A reference into another
/// workbook stays. Sheet names match without case.
#[wasm_bindgen(
    js_name = renameFormulaSheet,
    return_description = "The formula with the new name; the text unchanged when it can't be read as a formula."
)]
#[expect(
    unreachable_pub,
    reason = "wasm_bindgen exports need `pub`; re-exporting from the crate root instead grew these four exports by 157 B of code"
)]
pub fn rename_formula_sheet(
    #[wasm_bindgen(param_description = "Formula text.")] source: &str,
    #[wasm_bindgen(param_description = "Name of the sheet before.")] from: &str,
    #[wasm_bindgen(param_description = "Name of the sheet now.")] to: &str,
) -> String {
    let Some(lexemes) = lex(source) else {
        return source.to_owned();
    };

    let renamed = sheet_name_key(from);
    let mut out = String::with_capacity(source.len());
    let mut copied = 0;

    for reference in references(&lexemes) {
        let first = lexemes.partition_point(|lexeme| lexeme.start < reference.start);
        let Some(bang) = lexemes[first..]
            .iter()
            .take_while(|lexeme| lexeme.end <= reference.end)
            .find(|lexeme| matches!(lexeme.tok, Tok::Bang))
        else {
            continue;
        };

        let written = &source[reference.start..bang.start];
        let sheets = written
            .strip_prefix('\'')
            .and_then(|inner| inner.strip_suffix('\''))
            .map_or_else(|| written.to_owned(), |inner| inner.replace("''", "'"));
        if sheets.contains('[')
            || !sheets
                .split(':')
                .any(|sheet| sheet_name_key(sheet) == renamed)
        {
            continue;
        }

        let names: Vec<&str> = sheets
            .split(':')
            .map(|sheet| {
                if sheet_name_key(sheet) == renamed {
                    to
                } else {
                    sheet
                }
            })
            .collect();
        let quoted = names.iter().any(|name| sheet_name_needs_quotes(name));

        out.push_str(&source[copied..reference.start]);
        if quoted {
            out.push('\'');
            out.push_str(&names.join(":").replace('\'', "''"));
            out.push('\'');
        } else {
            out.push_str(&names.join(":"));
        }
        copied = bang.start;
    }

    out.push_str(&source[copied..]);
    out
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
        if matches!(sheet_of(&reference, &lexemes), OnSheet::Named(name) if sheet_name_key(name) == deleted)
        {
            out.push_str(&source[copied..reference.start]);
            out.push_str(FormulaError::Ref.shown_text());
            copied = reference.end;
        }
    }

    out.push_str(&source[copied..]);
    out
}

fn same_name(left: &str, right: &str) -> bool {
    left.to_lowercase() == right.to_lowercase()
}

/// The byte span of the column name in a structured reference token:
/// `[Column]`, `[@Column]` or `[[#Section],[Column]]`.
fn column_span(raw: &str) -> std::ops::Range<usize> {
    if let Some(separator) = raw.strip_prefix("[[").and_then(|inner| inner.find("],[")) {
        return separator + 5..raw.len() - 2;
    }
    let start = if raw.starts_with("[@") { 2 } else { 1 };
    start..raw.len() - 1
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
/// or 3-D reference, a table reference, `#REF!`, or a qualified name
/// (`Sheet2!Rate`, `Budget.xlsx!Total`).
struct Reference {
    /// The cell, spill (`A1#`) or range of a cell, range or 3-D reference,
    /// without its sheet qualifier. A table reference, `#REF!` and a name
    /// have none.
    ast: Option<Ast>,
    qualified: bool,
    /// A qualified name, which only [`write_references`] pairs with a node.
    name: bool,
    /// Byte offset of the reference, with its sheet or workbook qualifier.
    start: usize,
    /// Byte offset of the coordinates.
    coordinates_start: usize,
    end: usize,
}

impl Reference {
    /// A table reference or `#REF!` from lexeme `first` to lexeme `last`.
    const fn whole(lexemes: &[Lexeme<'_>], first: usize, last: usize) -> Self {
        Self {
            ast: None,
            qualified: false,
            name: false,
            start: lexemes[first].start,
            coordinates_start: lexemes[first].start,
            end: lexemes[last].end,
        }
    }

    /// A qualified name from lexeme `first` to the name at lexeme `last`.
    fn name(lexemes: &[Lexeme<'_>], first: usize, last: usize) -> Self {
        Self {
            name: true,
            ..Self::whole(lexemes, first, last)
        }
    }

    /// Whether the reference, as `source` spells it, reads the same as
    /// `node`, which is `written` in Excel's spelling.
    fn names_same_cells(&self, node: &Ast, source: &str, written: &str) -> bool {
        let Some(ast) = &self.ast else {
            return same_name(&source[self.start..self.end], written);
        };
        // The usual reference that an edit moved needs no text to tell.
        if let (Some(typed), Some(current)) = (corners(ast), corners(node)) {
            if typed != current {
                return false;
            }
        }
        let mut coordinates = String::new();
        write_ast(ast, &mut coordinates);
        written
            .strip_suffix(coordinates.as_str())
            .is_some_and(|qualifier| {
                same_name(qualifier, &source[self.start..self.coordinates_start])
            })
    }

    /// Whether the text ends with the spill suffix `#`.
    const fn spills(&self) -> bool {
        matches!(self.ast, Some(Ast::Func(Func::AnchorArray, ..)))
    }
}

/// The first and last row and column of a cell or range reference.
const fn corners(ast: &Ast) -> Option<[u32; 4]> {
    match ast {
        Ast::Cell(row, column, _) | Ast::AbsCell(_, row, column, _) => {
            Some([*row, *column, *row, *column])
        }
        Ast::Range(r0, c0, r1, c1, _) | Ast::AbsRange(_, r0, c0, r1, c1, _) => {
            Some([*r0, *c0, *r1, *c1])
        }
        _ => None,
    }
}

/// The sheet that a reference in a formula's text is on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OnSheet<'a> {
    /// No sheet is written: the sheet of the formula.
    OfFormula,
    Named(&'a str),
    /// A span of sheets, or a sheet of another workbook.
    Elsewhere,
}

fn sheet_of<'a>(reference: &Reference, lexemes: &'a [Lexeme<'_>]) -> OnSheet<'a> {
    if !reference.qualified && !reference.name {
        return OnSheet::OfFormula;
    }

    // One sheet is written as its name and a `!`.
    let first = lexemes.partition_point(|lexeme| lexeme.start < reference.start);
    match lexemes.get(first..first + 2) {
        Some(
            [Lexeme {
                tok: Tok::Ident(name, _),
                ..
            }, Lexeme { tok: Tok::Bang, .. }],
        ) => OnSheet::Named(name),
        _ => OnSheet::Elsewhere,
    }
}

/// Rewrite each reference through `rewrite` and replace the text of the
/// ones that change. A source that does not lex is not a formula the engine
/// accepts, so it is returned unchanged.
fn rewrite_references(source: &str, mut rewrite: impl FnMut(&mut Ast, OnSheet<'_>)) -> String {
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
        rewrite(&mut rewritten, sheet_of(&reference, &lexemes));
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
/// reference, or `#REF!`. Only a reference that names other cells than the
/// tree does is replaced, in Excel's spelling; the rest stays as written,
/// `a1` for `A1` included. So a formula whose references an edit moved and
/// the edit back returned reads as it was typed.
///
/// The references of the tree and of the text are paired in source order.
/// When the counts differ, they cannot be paired, and the whole formula is
/// written from the tree. Out of line: every reader of formula text calls it.
#[inline(never)]
pub(crate) fn write_references(source: &str, ast: &Ast, names: &WrittenNames<'_>) -> String {
    write_references_as(source, ast, names, Spelling::Typed)
}

/// How [`write_references_as`] writes a reference whose text names the same
/// cells as the tree in another spelling, as `data!a1` does for `Data!A1`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Spelling {
    Typed,
    /// As the workbook spells its names now: a rename that changes only the
    /// case of a name shows in the formulas that use it.
    Current,
}

pub(crate) fn write_references_as(
    source: &str,
    ast: &Ast,
    names: &WrittenNames<'_>,
    spelling: Spelling,
) -> String {
    // A qualified name pairs with its node when the name table tells the
    // bound ones apart, or when the tree holds none bound; else names stay
    // as written and only references pair.
    let pair_names = names.names.is_some() || !has_defined_name(ast);
    let spans: Vec<Reference> = lex(source).map_or_else(Vec::new, |lexemes| {
        references(&lexemes)
            .into_iter()
            .filter(|span| pair_names || !span.name)
            .collect()
    });
    let table = names.names.filter(|_| pair_names);
    let mut out = String::with_capacity(source.len());
    let mut copied = 0;
    let mut count = 0;
    for_each_reference(ast, pair_names, table, &mut |node| {
        let Some(span) = spans.get(count) else {
            count += 1;
            return;
        };
        count += 1;
        // A bound name of another workbook stays as written; a
        // sheet-qualified one writes its sheet's name now, and an unbound
        // one (in a defined name's formula) writes its text, which a sheet
        // rename may have changed.
        if matches!(node, Ast::DefinedName(id, _) if !table.is_some_and(|names_table| names_table.is_sheet_qualified(*id)))
        {
            return;
        }
        // The usual reference that no edit moved.
        if spelling == Spelling::Typed && !span.qualified && span.ast.as_ref() == Some(node) {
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
        let same = out[written..] == source[span.start..span.end]
            || (spelling == Spelling::Typed
                && span.names_same_cells(node, source, &out[written..]));
        if same {
            out.truncate(kept);
        } else {
            copied = span.end;
        }
    });

    debug_assert_eq!(count, spans.len(), "references of {source}");
    if count != spans.len() {
        out.clear();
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

/// Visit each reference of `ast` in source order: the nodes that
/// [`references`] finds in the text. With `names`, also each qualified
/// name: an unbound one written with `!`, and a bound one that `table`
/// writes with a qualifier.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node is walked through its children"
)]
fn for_each_reference(
    ast: &Ast,
    names: bool,
    table: Option<&NameTable>,
    visit: &mut NodeVisit<'_>,
) {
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
        Ast::Name(name) if names && name.contains('!') => visit(ast),
        Ast::DefinedName(id, _)
            if names && table.is_some_and(|names_table| names_table.is_written_qualified(*id)) =>
        {
            visit(ast);
        }
        _ => {
            ast.any_child(&mut |child| {
                for_each_reference(child, names, table, visit);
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
        (Some(Tok::Ident(..)), _) | (Some(Tok::Num(_)), Some(Tok::Colon | Tok::TrimColon(_))) => {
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
                name: false,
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
