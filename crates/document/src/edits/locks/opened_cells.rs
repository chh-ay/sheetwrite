//! Whether moves open cells that a protected range closes.
//!
//! A lock can read the moved cells from another sheet, and through other formulas. So what it
//! says is compared before and after the moves, instead of looking for what it reads.

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, Lines};

use crate::area_index::AreaIndex;
use crate::change::MoveChange;
use crate::edits::locks::closed_cells::{closed_cells, closed_ranges, Asked};
use crate::edits::problems::opened_cells_problem;
use crate::edits::workbook::{EditedSheet, ProtectedWorkbook};
use crate::ids::SheetId;
use crate::problem::Problem;

/// The closed cells before the moves, each where it has to be closed after them.
pub(in crate::edits) struct CellsToKeepClosed(Vec<(EditedSheet, Vec<Area>)>);

impl CellsToKeepClosed {
    /// `None` when no closed cell moves. Everything that the moves change is then open to
    /// whoever makes them, and that person may also open what a lock reads there.
    pub(in crate::edits) fn before(
        moves: &[&MoveChange],
        workbook: &dyn ProtectedWorkbook,
        asked: &Asked<'_>,
    ) -> Option<Self> {
        if moves.is_empty() {
            return None;
        }
        let places: Vec<_> = moves.iter().map(|moved| Places::after(moved)).collect();
        let sheets = workbook.sheets_with_ranges();
        let takes_any = |sheet: &EditedSheet| {
            let ranges = closed_ranges(workbook, asked, &sheet.sheet_id, &[sheet.whole]);
            let mut areas = ranges.iter().flat_map(|range| range.areas.as_slice());
            areas.any(|&area| after_all(&places, &sheet.sheet_id, area) != [area])
        };
        if !sheets.iter().any(takes_any) {
            return None;
        }

        let mut takes_closed_cells = false;
        let closed = sheets.into_iter().map(|sheet| {
            let mut after = Vec::new();
            for area in closed_on(&sheet, workbook, asked) {
                let there = after_all(&places, &sheet.sheet_id, area);
                takes_closed_cells |= there != [area];
                after.extend(there);
            }
            (sheet, after)
        });
        let kept: Vec<_> = closed.collect();
        takes_closed_cells.then_some(Self(kept))
    }

    /// Asked after the moves. Everything is calculated again by then.
    pub(in crate::edits) fn opened(
        &self,
        workbook: &dyn ProtectedWorkbook,
        asked: &Asked<'_>,
    ) -> Option<Problem> {
        self.0.iter().find_map(|(sheet, kept)| {
            let closed: AreaIndex = closed_on(sheet, workbook, asked).into_iter().collect();
            let opened = kept.iter().flat_map(|&area| {
                let still: Vec<Area> = closed.meeting(area).collect();
                area.without_all(&still)
            });
            opened_cells_problem(sheet, &opened.collect::<Vec<_>>())
        })
    }
}

fn closed_on(
    sheet: &EditedSheet,
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
) -> Vec<Area> {
    let sheet_id = &sheet.sheet_id;
    let ranges = closed_ranges(workbook, asked, sheet_id, &[sheet.whole]);
    let closed = ranges
        .iter()
        .flat_map(|range| closed_cells(workbook, sheet_id, range, &[sheet.whole], asked));
    closed.map(|cells| cells.area).collect()
}

fn after_all(places: &[Places<'_>], sheet_id: &SheetId, area: Area) -> Vec<Area> {
    places.iter().fold(vec![area], |areas, moved| {
        let parts = areas.into_iter();
        parts
            .flat_map(|part| moved.of_area(sheet_id, part))
            .collect()
    })
}

/// Where a move puts the cells of a sheet.
struct Places<'m> {
    moved: &'m MoveChange,
    /// For a sort, the new row of each sorted one, from the top.
    new_rows: Vec<u32>,
}

impl<'m> Places<'m> {
    fn after(moved: &'m MoveChange) -> Self {
        let new_rows = if let MoveChange::Permute(sort) = moved {
            let places = sort.order().reversed();
            let first = sort.rows().first();
            places.as_slice().iter().map(|row| first + row).collect()
        } else {
            Vec::new()
        };
        Self { moved, new_rows }
    }

    fn of_area(&self, sheet_id: &SheetId, area: Area) -> Vec<Area> {
        match self.moved {
            MoveChange::Shift { sheet, shift } if sheet == sheet_id => shift.pieces(area),
            MoveChange::Permute(sort) if sort.sheet_id() == sheet_id => {
                let sorted = sort.areas();
                let moved = sorted.iter().filter_map(|own| own.intersection(area));
                let rows = moved.flat_map(|part| self.sorted_rows(part, sort.rows().first()));
                let mut after = area.without_all(&sorted);
                after.extend(rows);
                after
            }
            // Nobody cuts a closed cell, so none goes to another sheet.
            MoveChange::Shift { .. } | MoveChange::CutToSheet { .. } | MoveChange::Permute(_) => {
                vec![area]
            }
        }
    }

    /// Rows that stay below each other stay one area.
    fn sorted_rows(&self, part: Area, first_sorted: u32) -> Vec<Area> {
        let own = part.lines(Axis::Row);
        let start = usize_from_u32(own.first() - first_sorted);
        let rows = &self.new_rows[start..start + usize_from_u32(own.count())];
        let runs = rows.chunk_by(|row, below| row + 1 == *below);
        let lines = runs.filter_map(|run| Lines::between(Axis::Row, run[0], run[run.len() - 1]));
        lines.map(|rows| part.with_lines(rows)).collect()
    }
}
