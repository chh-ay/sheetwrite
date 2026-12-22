//! What a menu entry does to all marked cells of a selection.

use sheetwrite_base::{Area, CellPos, Col, Row};
use sheetwrite_document::{Areas, WarningRule};

use super::{Content, ShownWarnings, Warning};
use crate::convert::u32_from_usize;
use crate::eval::text_entry::read_number_entry;
use crate::families::{is_resident, Module};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::CellKey;

/// Every kind of warning, in the order of their numbers.
const WARNINGS: [Warning; 6] = [
    Warning::ErrorValue,
    Warning::ShortYear,
    Warning::NumberAsText,
    Warning::InconsistentFormula,
    Warning::OmittedCells,
    Warning::EmptyReference,
];

impl CellStore {
    /// The marked numbers stored as text in these areas, each as four numbers:
    /// row, column, the number, and the place of its format in
    /// [`crate::files::csv::EntryFormat::ALL`].
    #[must_use]
    pub fn numbers_stored_as_text(&self, sheet: u32, areas: &[u32], rules: u32) -> Vec<f64> {
        if !is_resident(Module::Warnings) {
            return Vec::new();
        }

        self.numbers_as_text_family(SheetHandle::from_raw(sheet), areas, rules)
    }

    /// What ignoring the warnings shown in these areas makes of the ignored
    /// areas: for each rule its number, how many areas it has then, and their
    /// corners. No area for a rule that would have more than the document keeps.
    #[must_use]
    pub fn ignored_after(&self, sheet: u32, areas: &[u32], rules: u32) -> Vec<u32> {
        if !is_resident(Module::Warnings) {
            return Vec::new();
        }

        self.ignored_after_family(SheetHandle::from_raw(sheet), areas, rules)
    }

    /// The cells in the way of a formula that can't spill, as corners of areas.
    #[must_use]
    pub fn obstructing_cells(&self, sheet: u32, row: u32, column: u32) -> Vec<u32> {
        if !is_resident(Module::Warnings) {
            return Vec::new();
        }

        self.obstructing_cells_family(SheetHandle::from_raw(sheet), (row, column))
    }

    #[inline(never)]
    fn numbers_as_text_family(&self, sheet: SheetHandle, areas: &[u32], rules: u32) -> Vec<f64> {
        let shown = ShownWarnings::new(self, sheet, rules & Warning::NumberAsText.bit());
        let mut numbers = Vec::new();
        self.for_each_cell(sheet, areas, |key| {
            if shown.at(key).is_none() {
                return;
            }

            if let Content::Text(text) = shown.content(key) {
                if let Some(entry) = read_number_entry(text) {
                    numbers.extend([
                        f64::from(key.0),
                        f64::from(key.1),
                        entry.number,
                        f64::from(entry.format.index()),
                    ]);
                }
            }
        });

        numbers
    }

    #[inline(never)]
    fn ignored_after_family(&self, sheet: SheetHandle, areas: &[u32], rules: u32) -> Vec<u32> {
        let shown = ShownWarnings::new(self, sheet, rules);
        let mut marked = WARNINGS.map(|warning| (warning, ColumnRuns::default()));
        self.for_each_cell(sheet, areas, |key| {
            let warning = shown.at(key);
            for (_, runs) in marked.iter_mut().filter(|(kind, _)| warning == Some(*kind)) {
                runs.add(key);
            }
        });

        let mut answer = Vec::new();
        for (warning, runs) in marked {
            if runs.areas.is_empty() {
                continue;
            }

            let earlier = shown.ignored_by(warning.rule());
            let after = runs.added_to(&earlier, warning.rule(), areas);
            let corners = after.as_ref().map_or(&[][..], Areas::as_slice);
            answer.extend([u32::from(warning.number()), u32_from_usize(corners.len())]);
            answer.extend(corners.iter().flat_map(|area| corners_of(*area)));
        }

        answer
    }

    #[inline(never)]
    fn obstructing_cells_family(&self, sheet: SheetHandle, anchor: CellKey) -> Vec<u32> {
        let attempt = self
            .sheets
            .get(sheet.index())
            .and_then(|data| data.spill.attempt(anchor));
        let Some(range) = attempt else {
            return Vec::new();
        };

        let shown = ShownWarnings::new(self, sheet, 0);
        let mut runs = ColumnRuns::default();
        let corners = [anchor.0, anchor.1, range.row_end, range.col_end];
        self.for_each_cell(sheet, &corners, |key| {
            if key != anchor && !matches!(shown.content(key), Content::Blank) {
                runs.add(key);
            }
        });

        runs.areas.into_iter().flat_map(corners_of).collect()
    }

    /// Column by column, without what lies past the end of the sheet.
    fn for_each_cell(&self, sheet: SheetHandle, areas: &[u32], mut visit: impl FnMut(CellKey)) {
        let Some(data) = self.sheets.get(sheet.index()) else {
            return;
        };

        let row_end = u32_from_usize(data.cells.row_count());
        let column_end = u32_from_usize(data.cells.n_cols());
        for &[top, left, bottom, right] in areas.as_chunks::<4>().0 {
            for column in left..column_end.min(right.saturating_add(1)) {
                for row in top..row_end.min(bottom.saturating_add(1)) {
                    visit((row, column));
                }
            }
        }
    }
}

/// Cells in the order of their columns, as areas.
#[derive(Default)]
struct ColumnRuns {
    areas: Vec<Area>,
}

impl ColumnRuns {
    fn add(&mut self, key: CellKey) {
        let Some((row, col)) = Row::new(key.0).zip(Col::new(key.1)) else {
            return;
        };

        let cell = CellPos { row, col };
        match self.areas.last_mut() {
            Some(area) if area.last().col == col && area.last().row.index() + 1 == key.0 => {
                *area = Area::new(area.first(), cell);
            }
            _ => self.areas.push(Area::new(cell, cell)),
        }
    }

    /// The areas where the rule is ignored, with these added. `None` for more than
    /// the document keeps.
    fn added_to(self, earlier: &[Area], rule: WarningRule, selected: &[u32]) -> Option<Areas> {
        if self.areas.len() + earlier.len() <= Areas::COUNT_MAX {
            return Areas::joined(earlier.iter().chain(&self.areas).copied());
        }

        if rule != WarningRule::NumberAsText {
            return None;
        }

        let spans = self.spans_within(selected);
        if spans.len() > Areas::COUNT_MAX {
            return None;
        }

        let outside_spans = |area: &Area| {
            spans.iter().fold(vec![*area], |parts, span| {
                parts
                    .into_iter()
                    .flat_map(|part| part.without(*span))
                    .collect()
            })
        };
        let kept: Vec<Area> = earlier.iter().flat_map(outside_spans).collect();
        Areas::joined(kept.into_iter().chain(spans.iter().copied()))
    }

    /// One area from the first to the last marked cell of a column. Only typing
    /// makes a number stored as text, and typing ends the ignoring, so the
    /// selected cells between two of them can be ignored as well.
    fn spans_within(self, selected: &[u32]) -> Vec<Area> {
        let is_selected = |cells: Area| {
            let [first_row, first_column, last_row, last_column] = corners_of(cells);
            selected
                .as_chunks::<4>()
                .0
                .iter()
                .any(|&[top, left, bottom, right]| {
                    top <= first_row
                        && left <= first_column
                        && last_row <= bottom
                        && last_column <= right
                })
        };

        let mut spans = self.areas;
        spans.dedup_by(|later, span| {
            let joined = Area::new(span.first(), later.last());
            let is_joined = later.first().col == span.first().col && is_selected(joined);
            if is_joined {
                *span = joined;
            }

            is_joined
        });

        spans
    }
}

const fn corners_of(area: Area) -> [u32; 4] {
    let (first, last) = (area.first(), area.last());
    [
        first.row.index(),
        first.col.index(),
        last.row.index(),
        last.col.index(),
    ]
}

#[cfg(test)]
mod tests;
