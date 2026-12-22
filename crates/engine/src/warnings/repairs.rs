//! What the entries of Excel's menu beside a marked cell make of the cell. The
//! recorded cases are in `repairs/tests.rs`.

use sheetwrite_base::Axis;

use super::{CheckedCells, Content, Place};
use crate::calc::Tok;
use crate::eval::has_short_year;
use crate::families::{is_resident, Module};
use crate::formula_rewrite::{lex, translate_formula};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::CellKey;

/// The repairs that write one cell. The numbers cross from TypeScript.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Repair {
    YearsIn1900s = 1,
    YearsIn2000s = 2,
    FormulaFromAbove = 3,
    FormulaFromLeft = 4,
    AdjacentCells = 5,
}

impl Repair {
    const fn from_number(number: u32) -> Option<Self> {
        Some(match number {
            1 => Self::YearsIn1900s,
            2 => Self::YearsIn2000s,
            3 => Self::FormulaFromAbove,
            4 => Self::FormulaFromLeft,
            5 => Self::AdjacentCells,
            _ => return None,
        })
    }
}

impl CellStore {
    /// The text or formula of a cell after a repair, by its number in `Repair`;
    /// `None` when the repair doesn't apply to the cell.
    #[must_use]
    pub fn repaired_content(
        &self,
        sheet: u32,
        row: u32,
        column: u32,
        repair: u32,
    ) -> Option<String> {
        let repair = Repair::from_number(repair)?;
        is_resident(Module::Warnings)
            .then(|| {
                self.repaired_content_family(SheetHandle::from_raw(sheet), (row, column), repair)
            })
            .flatten()
    }

    #[inline(never)]
    fn repaired_content_family(
        &self,
        sheet: SheetHandle,
        key: CellKey,
        repair: Repair,
    ) -> Option<String> {
        let place = Place { sheet, key };
        let cells = CheckedCells::new(self);

        match repair {
            Repair::YearsIn1900s => self.with_full_years(&cells, place, "19"),
            Repair::YearsIn2000s => self.with_full_years(&cells, place, "20"),
            Repair::FormulaFromAbove => self.neighbour_formula(&cells, place, Axis::Row),
            Repair::FormulaFromLeft => self.neighbour_formula(&cells, place, Axis::Column),
            Repair::AdjacentCells => {
                let Content::Formula(entry) = cells.content(place) else {
                    return None;
                };
                if !cells.omits_cells(place, entry.ast.as_ref()?) {
                    return None;
                }

                Some(entry.source_with(&self.written_names(), |formula| {
                    cells.include_adjacent_cells(formula, sheet, 0)
                }))
            }
        }
    }

    fn with_full_years(
        &self,
        cells: &CheckedCells<'_>,
        place: Place,
        century: &str,
    ) -> Option<String> {
        match cells.content(place) {
            Content::Text(text) => with_full_year(text, century),
            Content::Formula(entry) => {
                formula_with_full_years(&entry.source(&self.written_names()), century)
            }
            Content::NotLoaded | Content::Blank | Content::Number | Content::Other => None,
        }
    }

    /// The formula of the cell before, moved by one row or column.
    fn neighbour_formula(
        &self,
        cells: &CheckedCells<'_>,
        place: Place,
        axis: Axis,
    ) -> Option<String> {
        let Content::Formula(own) = cells.content(place) else {
            return None;
        };
        let Content::Formula(neighbour) = cells.content(place.moved(axis, -1)?) else {
            return None;
        };
        if !cells.is_inconsistent_along(axis, place, own.ast.as_ref()?) {
            return None;
        }

        let (rows, columns) = match axis {
            Axis::Row => (1, 0),
            Axis::Column => (0, 1),
        };

        Some(translate_formula(
            &neighbour.source(&self.written_names()),
            rows,
            columns,
        ))
    }
}

/// The year is the last part of every date that Excel marks.
fn with_full_year(text: &str, century: &str) -> Option<String> {
    if !has_short_year(text) {
        return None;
    }

    let start = text.trim_end_matches(char::is_numeric).len();
    let (date, year) = text.split_at(start);
    let tens = if year.chars().count() == 1 { "0" } else { "" };
    Some(format!("{date}{century}{tens}{year}"))
}

fn formula_with_full_years(formula: &str, century: &str) -> Option<String> {
    let mut changed = String::with_capacity(formula.len());
    let mut copied = 0;
    for lexeme in lex(formula)? {
        let Tok::Str(text) = &lexeme.tok else {
            continue;
        };
        let Some(date) = with_full_year(text, century) else {
            continue;
        };

        // A date holds no quote to double.
        changed.extend([&formula[copied..lexeme.start], "\"", &date, "\""]);
        copied = lexeme.end;
    }

    changed.push_str(&formula[copied..]);
    (copied > 0).then_some(changed)
}

#[cfg(test)]
mod tests;
