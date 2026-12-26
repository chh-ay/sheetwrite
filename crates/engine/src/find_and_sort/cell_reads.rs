use super::*;

/// Text is the pool id of a calculated string.
#[derive(Clone, Copy)]
pub(super) enum FormulaShows {
    Error(FormulaError),
    Blank,
    Number(f64),
    Text(u32),
    Bool(bool),
}

/// The error comes first, then the value by kind, so a blank result stays blank instead of reading
/// as 0. Returns `None` when the cell has no key.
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

pub(super) fn cell_error(
    sheet: &SheetData,
    index: usize,
    slots: &FormulaStore,
) -> Option<FormulaError> {
    match sheet.cells.kind_at(index) {
        KIND_ERROR => Some(FormulaError::from_calculated_or_value_error(
            sheet.cells.resolved_payload_at(index),
        )),
        KIND_FORMULA => {
            key_for_index(sheet, index).and_then(|key| formula_error_at(sheet, key, slots))
        }
        _ => None,
    }
}

/// [`resolved_kind`] gives these: empty for a blank result too, one for a number, text or an error,
/// and one for a boolean.
pub(super) const CLASS_EMPTY: u8 = 0;
pub(super) const CLASS_NUMBER: u8 = 1;
pub(super) const CLASS_TEXT: u8 = 2;
pub(super) const CLASS_BOOL: u8 = 3;

pub(super) fn resolved_kind(sheet: &SheetData, index: usize, slots: &FormulaStore) -> u8 {
    match sheet.cells.kind_at(index) {
        KIND_NUMBER => CLASS_NUMBER,
        KIND_STRING | KIND_ERROR => CLASS_TEXT,
        KIND_BOOL => CLASS_BOOL,
        KIND_FORMULA => match resolve_formula_cell(sheet, index, slots) {
            Some(FormulaShows::Number(_)) => CLASS_NUMBER,
            Some(FormulaShows::Error(_) | FormulaShows::Text(_)) => CLASS_TEXT,
            Some(FormulaShows::Bool(_)) => CLASS_BOOL,
            Some(FormulaShows::Blank) | None => CLASS_EMPTY,
        },
        _ => CLASS_EMPTY,
    }
}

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

/// A boolean gives its text and an error its sentinel; numbers and blanks give `None`.
pub(super) fn resolved_text<'a>(
    sheet: &SheetData,
    strings: &'a StringStorage,
    index: usize,
    slots: &FormulaStore,
) -> Option<&'a str> {
    match sheet.cells.kind_at(index) {
        KIND_BOOL => Some(boolean_text(sheet.cells.num_at(index) != 0.0)),
        KIND_STRING => string_from_pool_ref(strings, sheet.cells.str_id_at(index)),
        KIND_ERROR => cell_error(sheet, index, slots).map(FormulaError::shown_text),
        KIND_FORMULA => match resolve_formula_cell(sheet, index, slots)? {
            FormulaShows::Bool(value) => Some(boolean_text(value)),
            FormulaShows::Text(id) => string_from_pool_ref(strings, id),
            FormulaShows::Error(error) => Some(error.shown_text()),
            FormulaShows::Blank | FormulaShows::Number(_) => None,
        },
        _ => None,
    }
}
