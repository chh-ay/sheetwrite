//! What a query reads from one cell: a formula cell's error or calculated
//! value, the cell's value class, its boolean, and the text a text test
//! compares.

use super::*;

/// What a formula cell shows: its formula's error, or its calculated value.
/// Text is the pool id of a calculated string.
#[derive(Clone, Copy)]
pub(super) enum FormulaShows {
    Error(FormulaError),
    Blank,
    Number(f64),
    Text(u32),
    Bool(bool),
}

/// Resolves the formula cell at `index`: its error first, then its calculated
/// value by kind, so a blank result is never read as the number 0 (#1338).
/// `None` when the cell has no key. Every query read of a formula cell goes
/// through here; the dense column kernels decode their own runs.
#[inline]
pub(super) fn resolve_formula_cell(
    sheet: &SheetData,
    index: usize,
    slots: &FormulaStore,
) -> Option<FormulaShows> {
    let key = key_for_index(sheet, index)?;
    if let Some(error) = formula_error_at(sheet, key, slots) {
        return Some(FormulaShows::Error(error));
    }
    Some(match sheet.cells.formula_value_kind(index) {
        FormulaValueKind::Number => FormulaShows::Number(sheet.cells.num_at(index)),
        FormulaValueKind::Text => FormulaShows::Text(sheet.cells.str_id_at(index)),
        FormulaValueKind::Bool => FormulaShows::Bool(sheet.cells.num_at(index) != 0.0),
        FormulaValueKind::Blank => FormulaShows::Blank,
    })
}

/// The error the cell at `index` shows: a typed error constant, a spilled
/// error, or its formula's error result.
pub(super) fn cell_error(
    sheet: &SheetData,
    index: usize,
    slots: &FormulaStore,
) -> Option<FormulaError> {
    match sheet.cells.kind_at(index) {
        KIND_ERROR => Some(FormulaError::of_payload(
            sheet.cells.resolved_payload_at(index),
        )),
        KIND_FORMULA => {
            key_for_index(sheet, index).and_then(|key| formula_error_at(sheet, key, slots))
        }
        _ => None,
    }
}

/// The value class of the cell at `index` that the filter rules test:
/// 0 empty or a blank result, 1 number, 2 text or error, 3 boolean.
pub(super) fn resolved_kind(sheet: &SheetData, index: usize, slots: &FormulaStore) -> u8 {
    match sheet.cells.kind_at(index) {
        KIND_NUMBER => 1,
        KIND_STRING | KIND_ERROR => 2,
        KIND_BOOL => 3,
        KIND_FORMULA => match resolve_formula_cell(sheet, index, slots) {
            Some(FormulaShows::Number(_)) => 1,
            Some(FormulaShows::Error(_) | FormulaShows::Text(_)) => 2,
            Some(FormulaShows::Bool(_)) => 3,
            Some(FormulaShows::Blank) | None => 0,
        },
        _ => 0,
    }
}

/// The text Excel shows for a boolean.
pub(super) const fn boolean_text(value: bool) -> &'static str {
    if value {
        "TRUE"
    } else {
        "FALSE"
    }
}

/// The boolean the cell at `index` shows, literal or calculated.
pub(super) fn boolean_cell_value(
    sheet: &SheetData,
    index: usize,
    slots: &FormulaStore,
) -> Option<bool> {
    match sheet.cells.kind_at(index) {
        KIND_BOOL => Some(sheet.cells.num_at(index) != 0.0),
        KIND_FORMULA => match resolve_formula_cell(sheet, index, slots)? {
            FormulaShows::Bool(value) => Some(value),
            FormulaShows::Error(_)
            | FormulaShows::Blank
            | FormulaShows::Number(_)
            | FormulaShows::Text(_) => None,
        },
        _ => None,
    }
}

/// The text a text test compares for the cell at `index`: a boolean's text,
/// a string, or an error's sentinel; `None` for numbers and blanks.
pub(super) fn resolved_text<'a>(
    sheet: &SheetData,
    strings: &'a StringStorage,
    index: usize,
    slots: &FormulaStore,
) -> Option<&'a str> {
    match sheet.cells.kind_at(index) {
        KIND_BOOL => Some(boolean_text(sheet.cells.num_at(index) != 0.0)),
        KIND_STRING => string_from_pool_ref(strings, sheet.cells.str_id_at(index)),
        KIND_ERROR => cell_error(sheet, index, slots).map(FormulaError::sentinel),
        KIND_FORMULA => match resolve_formula_cell(sheet, index, slots)? {
            FormulaShows::Bool(value) => Some(boolean_text(value)),
            FormulaShows::Text(id) => string_from_pool_ref(strings, id),
            FormulaShows::Error(error) => Some(error.sentinel()),
            FormulaShows::Blank | FormulaShows::Number(_) => None,
        },
        _ => None,
    }
}
