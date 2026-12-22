//! Excel's background error checking: which cells get a green triangle, and
//! why. The recorded cases are in `warnings/tests.rs`.

mod empty_reference;
mod omitted_cells;
mod references;

use sheetwrite_base::{Area, Axis};
use sheetwrite_document::WarningRule;
use wasm_bindgen::prelude::*;

use crate::calc::{is_moved_copy, Ast, Func, NodeTest};
use crate::cells::payload_str_id;
use crate::convert::usize_from_u32;
use crate::eval::{has_short_year, is_number_text};
use crate::families::{is_resident, Module};
use crate::formula_slots::FormulaStore;
use crate::sheet::{formula_error_with_entry, SheetData};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{
    string_from_pool_ref, CellKey, FormulaEntry, FormulaError, StringStorage,
    FORMULA_RECURSION_LIMIT, KIND_EMPTY, KIND_FORMULA, KIND_NUMBER, KIND_STRING,
};

/// The numbers cross to TypeScript, where 0 is a cell without a warning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Warning {
    ErrorValue = 1,
    ShortYear = 2,
    NumberAsText = 3,
    InconsistentFormula = 4,
    OmittedCells = 5,
    EmptyReference = 6,
}

impl Warning {
    #[expect(
        clippy::as_conversions,
        reason = "a fieldless enum's discriminant needs `as`"
    )]
    const fn number(self) -> u8 {
        self as u8
    }

    const fn bit(self) -> u32 {
        1 << self.number()
    }

    fn is_ignored_at(self, (row, column): CellKey, ignored: &[(WarningRule, Area)]) -> bool {
        let rule = match self {
            Self::ErrorValue => WarningRule::ErrorValue,
            Self::ShortYear => WarningRule::ShortYear,
            Self::NumberAsText => WarningRule::NumberAsText,
            Self::InconsistentFormula => WarningRule::InconsistentFormula,
            Self::OmittedCells => WarningRule::OmittedCells,
            Self::EmptyReference => WarningRule::EmptyReference,
        };

        ignored
            .iter()
            .any(|(ignored_rule, area)| *ignored_rule == rule && holds(*area, row, column))
    }
}

/// Excel shows the first of these that isn't ignored.
const TEXT_WARNINGS: [Warning; 2] = [Warning::ShortYear, Warning::NumberAsText];
const FORMULA_WARNINGS: [Warning; 5] = [
    Warning::ErrorValue,
    Warning::ShortYear,
    Warning::InconsistentFormula,
    Warning::OmittedCells,
    Warning::EmptyReference,
];

#[wasm_bindgen]
impl CellStore {
    /// The warning of each cell, row by row, as a number of `Warning` or 0.
    /// `rules` has bit `1 << number` for each rule that is on. `undefined`
    /// until the warnings family has loaded; the call asks for it.
    #[wasm_bindgen(js_name = getWarnings)]
    #[must_use]
    pub fn get_warnings(
        &self,
        sheet: u32,
        rows: &[u32],
        columns: &[u32],
        rules: u32,
    ) -> Option<Vec<u8>> {
        is_resident(Module::Warnings)
            .then(|| self.warnings_family(SheetHandle::from_raw(sheet), rows, columns, rules))
    }
}

impl CellStore {
    /// The warnings family's body of [`Self::get_warnings`].
    #[inline(never)]
    fn warnings_family(
        &self,
        handle: SheetHandle,
        rows: &[u32],
        columns: &[u32],
        rules: u32,
    ) -> Vec<u8> {
        let cells = CheckedCells::new(self);
        let ignored = self.objects.ignored_warnings(handle);

        rows.iter()
            .flat_map(|&row| columns.iter().map(move |&column| (row, column)))
            .map(|key| {
                let place = Place { sheet: handle, key };
                let is_shown = |warning: Warning| {
                    rules & warning.bit() != 0 && !warning.is_ignored_at(key, &ignored)
                };

                cells
                    .first_warning(place, &is_shown)
                    .map_or(0, Warning::number)
            })
            .collect()
    }
}

#[derive(Clone, Copy, Debug)]
struct Place {
    sheet: SheetHandle,
    key: CellKey,
}

impl Place {
    /// `None` before the first row or column.
    fn moved(self, axis: Axis, by: i32) -> Option<Self> {
        let (row, column) = self.key;
        let key = match axis {
            Axis::Row => (row.checked_add_signed(by)?, column),
            Axis::Column => (row, column.checked_add_signed(by)?),
        };

        Some(Self { key, ..self })
    }
}

/// What a cell holds, as far as the rules ask.
enum Content<'a> {
    NotLoaded,
    Blank,
    Number,
    Text(&'a str),
    Formula(&'a FormulaEntry),
    /// A logical, an error or a spilled value.
    Other,
}

#[derive(Clone, Copy)]
struct CheckedCells<'a> {
    sheets: &'a [SheetData],
    formulas: &'a FormulaStore,
    strings: &'a StringStorage,
}

impl<'a> CheckedCells<'a> {
    fn new(store: &'a CellStore) -> Self {
        Self {
            sheets: &store.sheets,
            formulas: &store.formula_slots,
            strings: &store.strings,
        }
    }

    /// A cell past the end of the sheet is blank.
    fn content(&self, place: Place) -> Content<'a> {
        let Some(sheet) = self.sheets.get(place.sheet.index()) else {
            return Content::Blank;
        };

        let (row, column) = (usize_from_u32(place.key.0), usize_from_u32(place.key.1));
        if !sheet.cells.contains_cell(row, column) {
            return Content::Blank;
        }

        let Some((kind, payload)) = sheet.cells.loaded_source_at(row, column) else {
            return Content::NotLoaded;
        };

        match kind {
            KIND_NUMBER => Content::Number,
            KIND_STRING => string_from_pool_ref(self.strings, payload_str_id(payload))
                .map_or(Content::Blank, Content::Text),
            KIND_FORMULA => sheet
                .formulas
                .get(place.key, self.formulas)
                .map_or(Content::Other, Content::Formula),
            KIND_EMPTY if sheet.cells.kind_at(sheet.cells.index(row, column)) == KIND_EMPTY => {
                Content::Blank
            }
            _ => Content::Other,
        }
    }

    fn first_warning(&self, place: Place, is_shown: &dyn Fn(Warning) -> bool) -> Option<Warning> {
        let first = |warnings: &[Warning], applies: &dyn Fn(Warning) -> bool| {
            warnings
                .iter()
                .copied()
                .find(|warning| is_shown(*warning) && applies(*warning))
        };

        match self.content(place) {
            Content::Text(text) => first(&TEXT_WARNINGS, &|warning| match warning {
                Warning::ShortYear => has_short_year(text),
                Warning::NumberAsText => is_number_text(text),
                Warning::ErrorValue
                | Warning::InconsistentFormula
                | Warning::OmittedCells
                | Warning::EmptyReference => false,
            }),
            Content::Formula(entry) => {
                let sheet = self.sheets.get(place.sheet.index())?;
                let error = formula_error_with_entry(sheet, place.key, Some(entry));
                if error == Some(FormulaError::Loading) {
                    return None;
                }

                let formula = entry.ast.as_ref()?;
                first(&FORMULA_WARNINGS, &|warning| match warning {
                    Warning::ErrorValue => {
                        error.is_some_and(|found| !is_wanted_error(found, formula))
                    }
                    Warning::ShortYear => any_node(
                        formula,
                        &mut |node| matches!(node, Ast::Str(text) if has_short_year(text)),
                    ),
                    Warning::InconsistentFormula => self.is_inconsistent(place, formula),
                    Warning::OmittedCells => self.omits_cells(place, formula),
                    Warning::EmptyReference => self.refers_to_blank(place, formula),
                    Warning::NumberAsText => false,
                })
            }
            Content::NotLoaded | Content::Blank | Content::Number | Content::Other => None,
        }
    }

    /// The cells on both sides hold the same formula, and this one another.
    fn is_inconsistent(&self, place: Place, formula: &Ast) -> bool {
        let formula_beside = |axis: Axis, by: i32| match self.content(place.moved(axis, by)?) {
            Content::Formula(entry) => entry.ast.as_ref(),
            Content::NotLoaded
            | Content::Blank
            | Content::Number
            | Content::Text(_)
            | Content::Other => None,
        };

        [(Axis::Row, (1, 0)), (Axis::Column, (0, 1))]
            .into_iter()
            .any(|(axis, step)| {
                let Some((before, after)) = formula_beside(axis, -1).zip(formula_beside(axis, 1))
                else {
                    return false;
                };

                !is_moved_copy(before, formula, step, place.sheet)
                    && is_moved_copy(before, after, (step.0 * 2, step.1 * 2), place.sheet)
            })
    }
}

/// A formula that says `NA()` asks for its `#N/A`.
fn is_wanted_error(error: FormulaError, formula: &Ast) -> bool {
    error == FormulaError::Na
        && any_node(formula, &mut |node| matches!(node, Ast::Func(Func::Na, ..)))
}

/// Whether `test` holds for a node of the formula. A tree deeper than formulas
/// may nest answers no.
fn any_node(ast: &Ast, test: &mut NodeTest<'_>) -> bool {
    any_node_at(ast, test, 0)
}

fn any_node_at(ast: &Ast, test: &mut NodeTest<'_>, depth: usize) -> bool {
    depth <= FORMULA_RECURSION_LIMIT
        && (test(ast) || ast.any_child(&mut |child| any_node_at(child, test, depth + 1)))
}

fn holds(area: Area, row: u32, column: u32) -> bool {
    (area.first().row.index()..=area.last().row.index()).contains(&row)
        && (area.first().col.index()..=area.last().col.index()).contains(&column)
}

#[cfg(test)]
mod tests;
