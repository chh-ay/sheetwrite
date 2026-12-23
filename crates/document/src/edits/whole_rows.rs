//! What protected ranges say about edits that take cells away or give them new
//! places. They are done as a whole or not at all: no cell can be skipped.

use sheetwrite_base::a1_notation::write_column_letters;
use sheetwrite_base::{Area, Axis, CellPos, Lines};

use crate::address::A1Reference;
use crate::edits::apply::Permissions;
use crate::edits::closed_cells::{
    closed_cells, closed_ranges, lock_references, ClosedBy, ClosedCells,
};
use crate::edits::problems::{refused_by_reason, RefusedCells};
use crate::edits::target::Target;
use crate::edits::workbook::{EditedSheet, ProtectedWorkbook};
use crate::formula::EndFromCell;
use crate::object_type::ObjectType;
use crate::problem::{Problem, ProblemCode, ProblemObject};
use crate::protected_range::ProtectedRange;

/// Why the cells can't be written, deleted, or go under a merge. Empty when they can.
pub(super) fn check_removal(
    cells: &Target<'_>,
    workbook: &dyn ProtectedWorkbook,
    given: &Permissions,
) -> Vec<RefusedCells> {
    let formulas = workbook.formula_references();
    let sheet_id = &cells.sheet.sheet_id;

    closed_ranges(workbook, given, sheet_id, &[cells.area])
        .iter()
        .flat_map(|range| {
            let closed = closed_cells(workbook, sheet_id, range, cells.area);
            refused_by_reason(range, cells.sheet, &closed, formulas)
        })
        .collect()
}

/// Why cells can't be cut from `source` and pasted on `target`. Empty when they
/// can.
///
/// A cut must not part cells from the ones that say whether they are locked, also
/// if the caller may change them.
pub(super) fn check_cut(
    source: &Target<'_>,
    target: &Target<'_>,
    workbook: &dyn ProtectedWorkbook,
    given: &Permissions,
) -> Vec<RefusedCells> {
    // A range can be elsewhere on the sheet than the cells that its lock reads.
    let whole_sheet = [Area::new(CellPos::A1, CellPos::LAST)];
    let mut refused = check_removal(source, workbook, given);
    for range in &workbook.protected_ranges(&source.sheet.sheet_id, &whole_sheet) {
        let on_sheet = RangeOnSheet::new(range, source.sheet, workbook);
        refused.extend(on_sheet.parted_by(source.area));
        refused.extend(on_sheet.moved_aside(source.area, target.area));
    }

    refused.extend(check_removal(target, workbook, given));
    for range in &workbook.protected_ranges(&target.sheet.sheet_id, &whole_sheet) {
        let on_sheet = RangeOnSheet::new(range, target.sheet, workbook);
        refused.extend(on_sheet.parted_by(target.area));
        refused.extend(on_sheet.covered_by(target.area));
    }

    refused
}

/// Why the rows can't be sorted; `rows` are the cells without a header. Empty when
/// they can.
///
/// Locked rows may be sorted if each keeps its lock: the sort has to take along
/// all cells of the range and all that the lock reads, and no row from outside.
pub(super) fn check_sort(
    rows: &Target<'_>,
    workbook: &dyn ProtectedWorkbook,
    given: &Permissions,
) -> Vec<RefusedCells> {
    let mut refused = Vec::new();
    let sheet_id = &rows.sheet.sheet_id;
    for range in &closed_ranges(workbook, given, sheet_id, &[rows.area]) {
        let closed = closed_cells(workbook, sheet_id, range, rows.area);
        if !closed.iter().all(has_lock_of_its_own) {
            let formulas = workbook.formula_references();
            refused.extend(refused_by_reason(range, rows.sheet, &closed, formulas));
        } else if !closed.is_empty() {
            let on_sheet = RangeOnSheet::new(range, rows.sheet, workbook);
            refused.extend(on_sheet.unsorted_by(rows.area));
        } else {
            // Without a locked row, any order will do.
        }
    }

    refused
}

/// Why whole rows or columns can't be moved. Empty when they can.
///
/// A range and its lock follow them, so locked cells may move. A range that is
/// closed as a whole stays where it is.
pub(super) fn check_line_move(
    lines: &Target<'_>,
    workbook: &dyn ProtectedWorkbook,
    given: &Permissions,
) -> Vec<RefusedCells> {
    let formulas = workbook.formula_references();
    let sheet_id = &lines.sheet.sheet_id;

    closed_ranges(workbook, given, sheet_id, &[lines.area])
        .iter()
        .flat_map(|range| {
            let mut closed = closed_cells(workbook, sheet_id, range, lines.area);
            closed.retain(|cells| !has_lock_of_its_own(cells));
            refused_by_reason(range, lines.sheet, &closed, formulas)
        })
        .collect()
}

/// Whether the lock of the range said so for these cells, and not for all.
const fn has_lock_of_its_own(cells: &ClosedCells) -> bool {
    matches!(cells.reason, ClosedBy::Lock(_))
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

    fn parts_lock(&self, place: Area, message: String, hint: &str) -> RefusedCells {
        let label = self.range.label.as_ref();
        let problem = Problem::new(ProblemCode::PartsLock, message)
            .with_hint(hint)
            .at(A1Reference::new(Some(&self.sheet.name), place))
            .about(ProblemObject {
                object_type: ObjectType::ProtectedRange,
                id: self.range.id.clone(),
                name: label.map(|name| name.as_str().to_owned()),
            });

        RefusedCells {
            problem,
            areas: vec![place],
        }
    }

    /// Whether taking `cells` leaves a part of a row, or of a column, behind.
    fn parted_by(&self, cells: Area) -> Option<RefusedCells> {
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
            Some(self.parts_lock(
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
    fn covered_by(&self, pasted: Area) -> Option<RefusedCells> {
        let mut read = self.read_for_all.iter().copied();
        let covered = read.find(|cells| cells.intersects(pasted))?;
        let place = A1Reference::new(Some(&self.sheet.name), covered);

        Some(self.parts_lock(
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
    fn moved_aside(&self, from: Area, to: Area) -> Option<RefusedCells> {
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
            Some(self.parts_lock(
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
    fn unsorted_by(&self, cells: Area) -> Vec<RefusedCells> {
        let mut refused = Vec::new();
        let areas = self.range.areas.as_slice().iter().copied();
        let own: Vec<Area> = areas.filter(|area| area.intersects(cells)).collect();

        let needed = own.iter().map(|area| area.lines(Axis::Column));
        let beside = self.read_beside.iter().copied();
        let read = beside.filter(|lines| lines.axis() == Axis::Column);
        for columns in needed.chain(read) {
            if !cells.lines(Axis::Column).covers(columns) {
                refused.push(self.parts_lock(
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
                refused.push(self.parts_lock(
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
            refused.push(self.parts_lock(
                read_cells,
                format!(
                    "{place} says which cells {} locks, so it can't be sorted.",
                    self.name()
                ),
                "Leave its row out of the sort.",
            ));
        }

        refused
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
