//! What protected ranges say about edits that take cells away or give them new
//! places. They are done as a whole or not at all: no cell can be skipped.

use sheetwrite_base::a1_notation::write_column_letters;
use sheetwrite_base::{Area, Axis, CellPos, Lines};

use crate::address::A1Reference;
use crate::block_area::area_of_block;
use crate::edits::apply::Permissions;
use crate::edits::closed_cells::{closed_cells, closed_ranges, lock_references, ClosedBy};
use crate::edits::problems::refused_by_reason;
use crate::edits::result::Problems;
use crate::edits::target::sheet_of;
use crate::edits::workbook::{EditedSheet, EditedWorkbook, ProtectedWorkbook};
use crate::formula::EndFromCell;
use crate::object_type::ObjectType;
use crate::problem::{Problem, ProblemCode, ProblemObject};
use crate::protected_range::ProtectedRange;

/// Why the cells can't be deleted, or go under a merge. Empty when they can.
#[must_use]
pub fn check_removal(
    cells: &A1Reference,
    workbook: &dyn EditedWorkbook,
    given: &Permissions,
) -> Problems {
    let sheet = match sheet_of(workbook, cells) {
        Ok(sheet) => sheet,
        Err(refusal) => return Problems::first_of(vec![*refusal]),
    };

    Problems::first_of(removal_problems(cells, &sheet, workbook, given))
}

/// Why cells can't be cut from `source` and pasted on `target`. Empty when they
/// can.
///
/// A cut must not part cells from the ones that say whether they are locked, also
/// if the caller may change them.
#[must_use]
pub fn check_cut(
    source: &A1Reference,
    target: &A1Reference,
    workbook: &dyn EditedWorkbook,
    given: &Permissions,
) -> Problems {
    let mut problems = Vec::new();
    for cells in [source, target] {
        let sheet = match sheet_of(workbook, cells) {
            Ok(sheet) => sheet,
            Err(refusal) => return Problems::first_of(vec![*refusal]),
        };

        problems.extend(removal_problems(cells, &sheet, workbook, given));
        let is_pasted = cells == target;
        // Also ranges beside the cells: their locks can read these cells.
        let whole_sheet = area_of_block(CellPos::A1, sheet.size);
        for range in &workbook.protected_ranges(&sheet.sheet_id, whole_sheet.as_slice()) {
            let on_sheet = RangeOnSheet::new(range, &sheet, workbook);
            let areas = cells.areas().iter().copied();

            problems.extend(areas.clone().filter_map(|area| on_sheet.parted_by(area)));
            if is_pasted {
                problems.extend(areas.filter_map(|area| on_sheet.covered_by(area)));
            } else {
                let moves = areas.zip(target.areas());
                problems.extend(moves.filter_map(|(from, to)| on_sheet.moved_aside(from, *to)));
            }
        }
    }

    Problems::first_of(problems)
}

/// Why the rows can't be sorted; `rows` are the cells without a header. Empty when
/// they can.
///
/// Locked rows may be sorted if each keeps its lock: the sort has to take along
/// all cells of the range and all that the lock reads, and no row from outside.
#[must_use]
pub fn check_sort(
    rows: &A1Reference,
    workbook: &dyn EditedWorkbook,
    given: &Permissions,
) -> Problems {
    let sheet = match sheet_of(workbook, rows) {
        Ok(sheet) => sheet,
        Err(refusal) => return Problems::first_of(vec![*refusal]),
    };

    let mut problems = Vec::new();
    for range in &closed_ranges(workbook, given, &sheet.sheet_id, rows.areas()) {
        let on_sheet = RangeOnSheet::new(range, &sheet, workbook);
        for &area in rows.areas() {
            let closed = closed_cells(workbook, &sheet.sheet_id, range, area);
            let is_sortable = closed
                .iter()
                .all(|cells| matches!(cells.reason, ClosedBy::Lock(_)));

            if !is_sortable {
                let formulas = workbook.formula_references();
                let refused = refused_by_reason(range, &sheet, &closed, formulas);
                problems.extend(refused.into_iter().map(|cells| cells.problem));
            } else if !closed.is_empty() {
                problems.extend(on_sheet.unsorted_by(area));
            } else {
                // Without a locked row, any order will do.
            }
        }
    }

    Problems::first_of(problems)
}

fn removal_problems(
    cells: &A1Reference,
    sheet: &EditedSheet,
    workbook: &dyn EditedWorkbook,
    given: &Permissions,
) -> Vec<Problem> {
    let formulas = workbook.formula_references();
    let ranges = closed_ranges(workbook, given, &sheet.sheet_id, cells.areas());

    ranges
        .iter()
        .flat_map(|range| cells.areas().iter().map(move |area| (range, *area)))
        .flat_map(|(range, area)| {
            let closed = closed_cells(workbook, &sheet.sheet_id, range, area);
            refused_by_reason(range, sheet, &closed, formulas)
        })
        .map(|refused| refused.problem)
        .collect()
}

/// A protected range and the lines that its lock reads.
struct RangeOnSheet<'w> {
    range: &'w ProtectedRange,
    sheet: &'w EditedSheet,
    /// Columns that are read in the row of each cell, or rows that are read in its
    /// column.
    read_beside: Vec<Lines>,
    /// Cells that are read for more than one row.
    read_for_all: Vec<Area>,
}

impl<'w> RangeOnSheet<'w> {
    fn new(
        range: &'w ProtectedRange,
        sheet: &'w EditedSheet,
        workbook: &dyn ProtectedWorkbook,
    ) -> Self {
        let first_cell = range.areas.first_cell();
        let mut read_beside = Vec::new();
        let mut read_for_all = Vec::new();

        let locks = range.locked_when.iter();
        for reference in locks.flat_map(|lock| lock_references(workbook, range, lock)) {
            let is_elsewhere = reference
                .sheet_id
                .as_ref()
                .is_some_and(|sheet_id| *sheet_id != sheet.sheet_id);
            let Some(read) = reference.seen_from(first_cell).area() else {
                continue;
            };
            if is_elsewhere {
                continue;
            }

            let is_relative =
                |ends: [EndFromCell; 2]| ends.into_iter().any(|end| end.distance().is_some());
            if is_relative(reference.rows) {
                read_beside.push(read.lines(Axis::Column));
            } else {
                read_for_all.push(read);
            }
            if is_relative(reference.columns) {
                read_beside.push(read.lines(Axis::Row));
            }
        }

        Self {
            range,
            sheet,
            read_beside,
            read_for_all,
        }
    }

    fn name(&self) -> String {
        self.range.label.as_ref().map_or_else(
            || "a protected range".to_owned(),
            |label| format!("the protected range {}", label.as_str()),
        )
    }

    fn problem(&self, place: Area, message: String, hint: &str) -> Problem {
        Problem::new(ProblemCode::Protected, message)
            .with_hint(hint)
            .at(A1Reference::new(Some(&self.sheet.name), place))
            .about(ProblemObject {
                object_type: ObjectType::ProtectedRange,
                id: self.range.id.clone(),
                name: self
                    .range
                    .label
                    .as_ref()
                    .map(|label| label.as_str().to_owned()),
            })
    }

    /// Whether taking `cells` leaves a part of a row, or of a column, behind.
    fn parted_by(&self, cells: Area) -> Option<Problem> {
        let own = self.range.areas.as_slice().iter();
        let mut pairs = own.flat_map(|area| self.read_beside.iter().map(move |read| (area, read)));

        pairs.find_map(|(area, read)| {
            // For columns that are read, the row is what has to stay together.
            let (across, along) = (read.axis(), read.axis().other());
            let touched = cells.lines(along).intersection(area.lines(along))?;
            let taken = cells.lines(across);
            let is_taken = [area.lines(across), *read].map(|lines| taken.covers(lines));
            let is_touched = [area.lines(across), *read].map(|lines| taken.meets(lines));
            if is_taken == [true, true] || is_touched == [false, false] {
                return None;
            }

            let whole = match along {
                Axis::Row => "rows",
                Axis::Column => "columns",
            };
            Some(self.problem(
                area.with_lines(touched),
                format!(
                    "{} belong together: {} says whether {} locks them.",
                    capital(&name_of(touched)),
                    name_of(*read),
                    self.name()
                ),
                &format!("Move the whole {whole} instead."),
            ))
        })
    }

    /// Whether cells are pasted on those that are read for all rows.
    fn covered_by(&self, pasted: Area) -> Option<Problem> {
        let mut read = self.read_for_all.iter().copied();
        let covered = read.find(|cells| cells.intersects(pasted))?;
        let place = A1Reference::new(Some(&self.sheet.name), covered);

        Some(self.problem(
            covered,
            format!(
                "{place} says which cells {} locks, so nothing can be moved there.",
                self.name()
            ),
            "Move the cells to another place, or write the values there.",
        ))
    }

    /// Whether a part of the range goes to other columns, or rows, with what it
    /// reads there. One lock can't read both places.
    fn moved_aside(&self, from: Area, to: Area) -> Option<Problem> {
        let own = self.range.areas.as_slice();
        let mut axes = self.read_beside.iter().map(|read| read.axis());

        axes.find_map(|across| {
            let is_aside = from.lines(across).first() != to.lines(across).first();
            let taken = own.iter().find_map(|area| area.intersection(from))?;
            let stays = own.iter().any(|area| !from.covers(*area));
            if !is_aside || !stays {
                return None;
            }

            let (moved, others) = match across {
                Axis::Column => ("rows", "columns"),
                Axis::Row => ("columns", "rows"),
            };
            Some(self.problem(
                taken,
                format!(
                    "Only some {moved} of {} would move to other {others}, and its lock reads the \
                     same {others} for all.",
                    self.name()
                ),
                &format!("Move them to the same {others}, or move the whole range."),
            ))
        })
    }

    /// Why a locked row would lose its lock in a sort of `cells`.
    fn unsorted_by(&self, cells: Area) -> Vec<Problem> {
        let mut problems = Vec::new();
        let areas = self.range.areas.as_slice().iter().copied();
        let own: Vec<Area> = areas.filter(|area| area.intersects(cells)).collect();

        let needed = own.iter().map(|area| area.lines(Axis::Column));
        let beside = self.read_beside.iter().copied();
        let read = beside.filter(|lines| lines.axis() == Axis::Column);
        for columns in needed.chain(read) {
            if !cells.lines(Axis::Column).covers(columns) {
                problems.push(self.problem(
                    cells,
                    format!(
                        "The sort leaves out a part of {}, which belongs to the locked rows of {}.",
                        name_of(columns),
                        self.name()
                    ),
                    "Sort the whole rows.",
                ));
            }
        }

        let sorted = cells.lines(Axis::Row);
        for area in own {
            let inside = area.lines(Axis::Row);
            if !inside.covers(sorted) {
                problems.push(self.problem(
                    cells,
                    format!(
                        "The sort goes past {}, which has {}. A locked row could leave it.",
                        self.name(),
                        name_of(inside)
                    ),
                    "Sort only rows inside the range.",
                ));
            }
        }

        let fixed = self.read_for_all.iter().copied();
        for read_cells in fixed.filter(|read_cells| read_cells.intersects(cells)) {
            let place = A1Reference::new(Some(&self.sheet.name), read_cells);
            problems.push(self.problem(
                read_cells,
                format!(
                    "{place} says which cells {} locks, so it can't be sorted.",
                    self.name()
                ),
                "Leave its row out of the sort.",
            ));
        }

        problems
    }
}

/// Such as `rows 5 to 9` or `column H`.
fn name_of(lines: Lines) -> String {
    let line = |index: u32| match lines.axis() {
        Axis::Row => (index + 1).to_string(),
        Axis::Column => {
            let mut letters = String::new();
            write_column_letters(index, &mut letters);
            letters
        }
    };
    let kind = match lines.axis() {
        Axis::Row => "row",
        Axis::Column => "column",
    };

    let (first, last) = (line(lines.first()), line(lines.last()));
    if first == last {
        format!("{kind} {first}")
    } else {
        format!("{kind}s {first} to {last}")
    }
}

fn capital(text: &str) -> String {
    let mut characters = text.chars();
    let first = characters
        .next()
        .map(|character| character.to_ascii_uppercase());

    first.into_iter().chain(characters).collect()
}

#[cfg(test)]
mod tests;
