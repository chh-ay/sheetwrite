//! Formulas as text: checking, colouring, rewriting and converting them for Excel files.

use sheetwrite_base::{Area, CellPos, Col, Row};
use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;

/// Whether formula text is DAX that Excel's data model evaluates, as its
/// measure dialog checks a formula: DAX syntax and functions; names are not
/// resolved. `undefined` until the DAX family has loaded; the call asks for it.
#[wasm_bindgen(
    js_name = checkDaxSyntax,
    return_description = "`true` when the text is DAX with known functions, `false` when not, `undefined` while the DAX family loads."
)]
#[must_use]
pub fn check_dax_syntax(
    #[wasm_bindgen(param_description = "Formula text, with or without the leading `=`.")]
    text: &str,
) -> Option<bool> {
    sheetwrite_engine::check_dax_syntax(text)
}

/// Renames a table, a column or a measure in a DAX formula, as Excel
/// updates the model's formulas.
#[wasm_bindgen(
    js_name = renameDaxReference,
    return_description = "The renamed formula; `undefined` when the text is not DAX or while the DAX family loads."
)]
#[must_use]
pub fn rename_dax_reference(
    #[wasm_bindgen(param_description = "Formula text.")] source: &str,
    #[wasm_bindgen(
        param_description = "Table whose references change; empty, with a `column`, means `[Name]` references without a table."
    )]
    table: &str,
    #[wasm_bindgen(
        param_description = "Column or measure to rename; empty renames the table itself."
    )]
    column: &str,
    #[wasm_bindgen(param_description = "The new name.")] to: &str,
) -> Option<String> {
    sheetwrite_engine::rename_dax_reference(source, table, column, to)
}

/// Move the relative references of a copied formula by the distance from
/// its source cell to its target cell. Absolute parts stay; a reference
/// moved off the sheet becomes `#REF!`.
#[wasm_bindgen(
    js_name = translateFormula,
    return_description = "The formula with its relative references moved; the text unchanged when it can't be read as a formula."
)]
#[must_use]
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
    sheetwrite_engine::translate_formula(source, row_delta, col_delta)
}

/// Where a range that the host keeps itself, such as a chart's source, is after
/// a block of cells moves: by the rule of the references in formulas.
#[wasm_bindgen(
    js_name = rangeAfterCellMove,
    return_description = "Sheet, first row, first column, last row and last column after the move; empty when all cells of the range were deleted or pasted over; `undefined` when the range keeps its place."
)]
#[must_use]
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
    sheetwrite_engine::range_after_cell_move(range, block, shift)
}

/// The cells of a range outside other ranges of the same sheet: what undo
/// still writes of a range when someone else has written in it since.
#[wasm_bindgen(
    js_name = rangeWithout,
    return_description = "First row, first column, last row and last column of each part that is left, one after the other."
)]
#[must_use]
pub fn range_without(
    #[wasm_bindgen(param_description = "First row, first column, last row and last column.")]
    range: &[u32],
    #[wasm_bindgen(param_description = "The same four numbers for each range to leave out.")]
    holes: &[u32],
) -> Vec<u32> {
    let mut left = Vec::new();
    for area in areas_of(range) {
        left.extend(corners_of(area.without_all(&areas_of(holes)).into_iter()));
    }
    left
}

/// First row, first column, last row and last column of each area.
pub(crate) fn corners_of(areas: impl Iterator<Item = Area>) -> Vec<u32> {
    let mut corners = Vec::new();
    for area in areas {
        let (first, last) = (area.first(), area.last());
        corners.extend_from_slice(&[
            first.row.index(),
            first.col.index(),
            last.row.index(),
            last.col.index(),
        ]);
    }
    corners
}

/// The areas that [`corners_of`] writes. Those that can't exist are left out.
pub(crate) fn areas_of(corners: &[u32]) -> Vec<Area> {
    let ranges = corners.as_chunks().0;
    let mut areas = Vec::with_capacity(ranges.len());
    for &[top, left, bottom, right] in ranges {
        if let (Some(first), Some(last)) = (cell_at(top, left), cell_at(bottom, right)) {
            areas.push(Area::new(first, last));
        }
    }
    areas
}

fn cell_at(row: u32, column: u32) -> Option<CellPos> {
    Some(CellPos {
        row: Row::new(row)?,
        col: Col::new(column)?,
    })
}

/// Follow edits of one sheet in every reference to that sheet, as the
/// formulas in cells do. For a formula text that is kept outside the cells: in
/// an undo step, a rule or a name. References to other sheets stay.
#[wasm_bindgen(
    js_name = formulaAfterEdit,
    return_description = "The formula with its references adjusted; the text unchanged when it can't be read as a formula."
)]
#[must_use]
pub fn formula_after_edit(
    #[wasm_bindgen(param_description = "Formula text.")] source: &str,
    #[wasm_bindgen(param_description = "Name of the edited sheet.")] edited_sheet: &str,
    #[wasm_bindgen(param_description = "`true` when the formula is on the edited sheet.")]
    on_edited_sheet: bool,
    #[wasm_bindgen(
        param_description = "The edits in order, one after the other in one array, zero-based. Rows: `0, first, count` inserted, `1, first, count` deleted, `2, first, count, to` moved, where `to` is the first of them afterwards. Columns: the same with 3, 4 and 5. Cells: `6, row, column, rows, columns, toRow, toColumn` cut and pasted, and with 7 for Insert or Delete with Shift cells."
    )]
    edits: &[u32],
) -> String {
    sheetwrite_engine::formula_after_edit(source, edited_sheet, on_edited_sheet, edits)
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
#[must_use]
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
    sheetwrite_engine::rename_structured_reference(source, table, column, to)
}

/// Rename columns of a table in the structured references of a formula, all at
/// once, so two columns can trade their names. `before` and `after` list the
/// names of the table's columns. Names match without case.
#[wasm_bindgen(
    js_name = renameTableColumns,
    return_description = "The formula with the new names; the text unchanged when it can't be read as a formula."
)]
#[must_use]
pub fn rename_table_columns(
    #[wasm_bindgen(param_description = "Formula text.")] source: &str,
    #[wasm_bindgen(param_description = "Name of the table.")] table: &str,
    #[wasm_bindgen(param_description = "Names of its columns before.")] before: Vec<String>,
    #[wasm_bindgen(param_description = "Names of the same columns now.")] after: Vec<String>,
    #[wasm_bindgen(
        param_description = "Whether the formula is in the table, where it can leave the table's name out."
    )]
    is_in_table: bool,
) -> String {
    sheetwrite_engine::rename_table_columns(source, table, &before, &after, is_in_table)
}

/// The names of a saved table's columns after its header cells, as Excel names
/// them when a person types into a header: a taken name gets a number.
#[wasm_bindgen(
    js_name = namesFromHeaders,
    return_description = "The names of all columns, or `undefined` when they can't be those of a table."
)]
#[must_use]
pub fn names_from_headers(
    #[wasm_bindgen(param_description = "Names of the table's columns.")] names: Vec<String>,
    #[wasm_bindgen(param_description = "Positions of the columns whose header differs.")]
    positions: &[u32],
    #[wasm_bindgen(param_description = "The text in each of these headers.")] texts: Vec<String>,
    #[wasm_bindgen(param_description = "The number in each of them, or NaN for a text.")]
    numbers: &[f64],
) -> Option<Vec<String>> {
    sheetwrite_engine::names_from_headers(&names, positions, &texts, numbers)
}

/// Write the new name of a renamed sheet in each reference and qualified name
/// of a formula, also at either end of a 3-D reference. A reference into another
/// workbook stays. Sheet names match without case.
#[wasm_bindgen(
    js_name = renameFormulaSheet,
    return_description = "The formula with the new name; the text unchanged when it can't be read as a formula."
)]
#[must_use]
pub fn rename_formula_sheet(
    #[wasm_bindgen(param_description = "Formula text.")] source: &str,
    #[wasm_bindgen(param_description = "Name of the sheet before.")] from: &str,
    #[wasm_bindgen(param_description = "Name of the sheet now.")] to: &str,
) -> String {
    sheetwrite_engine::rename_formula_sheet(source, from, to)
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
#[must_use]
pub fn remove_formula_sheet(
    #[wasm_bindgen(param_description = "Formula text.")] source: &str,
    #[wasm_bindgen(param_description = "Name of the deleted sheet.")] sheet: &str,
) -> String {
    sheetwrite_engine::remove_formula_sheet(source, sheet)
}

/// The first syntax error of a formula, as the engine's parser finds it.
#[wasm_bindgen]
#[derive(Debug)]
pub struct FormulaSyntaxError(pub(crate) sheetwrite_engine::FormulaSyntaxError);

/// The tokens of formula text: four `u32` per token, `kind`, `from` and `to`
/// (UTF-16 offsets into `source`) and `space` (1 when whitespace comes before the
/// token). A leading `=` is not a token. The lexer never stops at an error:
/// text it cannot read is a bad token, and an open quote or bracket runs to
/// the end of the text.
///
/// `kind` is 0 number, 1 text, 2 `TRUE` or `FALSE` as a value, 3 error
/// constant, 4 name (a function, reference, defined name, table or sheet),
/// 5 quoted sheet name, 6 table reference in brackets, 7 operator, 8 `:`,
/// 9 `!`, 10 `#`, 11 `,`, 12 `;`, 13 `(`, 14 `)`, 15 `{`, 16 `}`, 17 bad text.
#[wasm_bindgen(
    js_name = formulaTokens,
    return_description = "Four numbers per token, in text order: kind, start, end and space."
)]
#[must_use]
pub fn formula_tokens(
    #[wasm_bindgen(param_description = "Formula text, with or without the leading `=`.")]
    source: &str,
) -> Vec<u32> {
    sheetwrite_engine::formula_tokens(source)
}

/// The first syntax error in formula text, or `undefined` when the engine's
/// parser reads the whole formula. A leading `=` is optional, as for a cell.
#[wasm_bindgen(
    js_name = checkFormulaSyntax,
    return_description = "The first syntax error, with its UTF-16 span and message; `undefined` when the formula parses."
)]
#[must_use]
pub fn check_formula_syntax(
    #[wasm_bindgen(param_description = "Formula text, with or without the leading `=`.")]
    source: &str,
) -> Option<FormulaSyntaxError> {
    sheetwrite_engine::check_formula_syntax(source).map(FormulaSyntaxError)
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
    reason = "wasm-bindgen export: the host passes flat values and lists, and wasm-bindgen gives a list of strings as a `Vec`"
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
) -> Result<Vec<String>, JsError> {
    sheetwrite_engine::convert_xlsx_formulas(
        joined,
        ends,
        exporting,
        legacy,
        &table_names,
        table,
        changed_indices,
    )
    .map_err(JsError::new)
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
) -> Result<Vec<u32>, JsError> {
    sheetwrite_engine::xlsx_array_formulas(joined, ends).map_err(JsError::new)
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
    reason = "wasm-bindgen export: the host passes flat values and lists, and wasm-bindgen gives a list of strings as a `Vec`"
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
) -> Result<Vec<String>, JsError> {
    sheetwrite_engine::export_xlsx_formulas(
        joined,
        ends,
        &table_names,
        table,
        changed_indices,
        dynamic_arrays,
    )
    .map_err(JsError::new)
}

/// Names the engine accepts.
/// @enginePublic The formula contract checks the engine's names against the function inventory.
#[wasm_bindgen::prelude::wasm_bindgen(
    js_name = functionNames,
    return_description = "Every name once, sorted."
)]
#[must_use]
pub fn function_names() -> Vec<String> {
    sheetwrite_engine::function_names()
}

#[wasm_bindgen]
impl CellStore {
    /// The result `source` (a formula with its leading `=`) would have in the
    /// cell `[sheet, row, column]`, without changing the store, as
    /// [`Self::preview_formula`] gives it. Writes five numbers into `out`
    /// (status, kind, number, rows, columns; see `formula-preview-result.ts`
    /// in core) and returns the text of a text or error value. Plain numbers
    /// keep the export free of an object that JavaScript must free.
    #[wasm_bindgen(js_name = previewFormula)]
    #[must_use]
    pub fn preview_formula_fields(
        &self,
        cell: &[u32],
        source: &str,
        out: &mut [f64],
    ) -> Option<String> {
        self.0.preview_formula_fields(cell, source, out)
    }

    /// As [`Self::preview_formula_fields`], with a value in the cell
    /// `[sheet, row, column]` instead of its content. `kind` numbers the value
    /// as a preview's kind does: 0 blank, 1 the number `number`, 2 the text
    /// `text`, 3 the logical `number != 0`.
    #[wasm_bindgen(js_name = previewFormulaWith)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars and typed arrays"
    )]
    #[must_use]
    pub fn preview_formula_with_fields(
        &mut self,
        cell: &[u32],
        source: &str,
        kind: u8,
        number: f64,
        text: &str,
        out: &mut [f64],
    ) -> Option<String> {
        self.0
            .store_for_old_calls()
            .preview_formula_with_fields(cell, source, kind, number, text, out)
    }

    /// Same-sheet calculation prerequisites for `start_row..end_row` × `columns`,
    /// as flat `row_start, row_end, col_start, col_end` rectangles with
    /// exclusive ends.
    ///
    /// The walk follows each read into the formula cells it reaches, so for
    /// `H = F - G` and `F = D - E` it reports `D`, `E`, `F`, and `G`.
    /// Spill children follow their anchor; attempted spill destinations are also
    /// prerequisites because admission must establish that those cells are empty.
    /// Reads of other sheets are skipped. `max_cells` bounds the walk: a read larger than
    /// the remaining budget is skipped, so one whole-column range cannot make a
    /// window demand the full column. Rectangles are disjoint and ascend by
    /// column, then by row.
    #[wasm_bindgen(js_name = formulaReadBands)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the sheet, row band, columns and cap as plain arguments, without building an object per call"
    )]
    pub fn formula_read_bands(
        &self,
        sheet: u32,
        start_row: usize,
        end_row: usize,
        columns: &[u32],
        max_cells: usize,
    ) -> Vec<u32> {
        self.0
            .formula_read_bands(sheet, start_row, end_row, columns, max_cells)
    }
}

#[wasm_bindgen]
impl FormulaSyntaxError {
    /// The UTF-16 offset where the marked text starts.
    #[wasm_bindgen(getter, js_name = from)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn from(&self) -> u32 {
        self.0.from()
    }

    /// The UTF-16 offset where the marked text ends.
    #[wasm_bindgen(getter, js_name = to)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn to(&self) -> u32 {
        self.0.to()
    }

    /// The text ends before the formula is complete: a value, a `)` or `}`,
    /// or a closing quote or bracket is missing at the end. Typing on
    /// usually completes it.
    #[wasm_bindgen(getter, js_name = incomplete)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn incomplete(&self) -> bool {
        self.0.incomplete()
    }

    /// The parser or lexer's explanation of the marked syntax error.
    #[wasm_bindgen(getter, js_name = message)]
    #[must_use]
    pub fn message(&self) -> String {
        self.0.message()
    }
}
