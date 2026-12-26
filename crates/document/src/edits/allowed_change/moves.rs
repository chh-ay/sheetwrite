//! What protected ranges say about changes that take cells away or give them new
//! places. They are made as a whole or not at all: no cell can be skipped.

use sheetwrite_base::a1_notation::write_column_letters;
use sheetwrite_base::{Area, Axis, Cut, LineShift, Lines, PartShift, Shift};

use super::AllowedChange;
use crate::address::A1Reference;
use crate::block_area::{cells_not_left_alone, cells_of};
use crate::change::row_sort::RowSort;
use crate::change::Change;
use crate::edits::apply::Permissions;
use crate::edits::closed_cells::{
    closed_cells, closed_ranges, lock_references, locked_on_sheet, refused_content,
    refused_on_sheet, ClosedBy,
};
use crate::edits::problems::{fixed_problem, not_loaded_problem, refused_by_reason};
use crate::edits::target::Target;
use crate::edits::workbook::{CalculatedCells, EditedSheet, EditedWorkbook, ProtectedWorkbook};
use crate::formula::EndFromCell;
use crate::ids::ObjectScope;
use crate::moved_cells::MadeBy;
use crate::object::change::{ObjectChange, ObjectChanges};
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::problem::{Problem, ProblemCode, ProblemObject};
use crate::protected_range::ProtectedRange;
use crate::sheet_area::SheetArea;
use crate::sheet_protection::SheetAction;
use crate::sort_keys::SortKeys;
use crate::sorted_rows::RowOrder;
use crate::style_runs::StyleRuns;

/// `Err` says why the cells have to stay where they are.
pub(in crate::edits) type Judged<T> = Result<T, Vec<Problem>>;

impl AllowedChange {
    /// More than one change when an insert makes blank lines fall off the end of the sheet.
    pub(in crate::edits) fn shift(
        sheet: &EditedSheet,
        shift: Shift,
        workbook: &dyn EditedWorkbook,
        given: &Permissions,
    ) -> Judged<Vec<Self>> {
        none_or(shift_problems(
            sheet,
            shift,
            MadeBy::ThisPerson,
            workbook,
            given,
        ))?;

        let past_the_end = match shift {
            Shift::Lines(lines) => lines_past_the_end(sheet, lines),
            Shift::Part(_) | Shift::Cut(_) => None,
        };
        let fallen_off = past_the_end.map(|lines| Shift::Lines(LineShift::Remove(lines)));
        let shifts = fallen_off.into_iter().chain([shift]);
        let change = |shift| {
            Self::of_this_person(Change::Shift {
                sheet: sheet.sheet_id.clone(),
                shift,
            })
        };
        Ok(shifts.map(change).collect())
    }

    /// Also for a cut inside of one sheet. The second change keeps the locks of the cells
    /// that it empties.
    pub(in crate::edits) fn cut_to_sheet(
        source: &EditedSheet,
        target: &EditedSheet,
        cut: Cut,
        workbook: &dyn EditedWorkbook,
        given: &Permissions,
    ) -> Judged<Vec<Self>> {
        none_or(cut_problems(source, target, cut, workbook, given))?;
        let moved = Change::cut_between(&source.sheet_id, &target.sheet_id, cut);
        let locks = kept_locks(source, target, cut, workbook);
        let changes = std::iter::once(moved).chain(locks);
        Ok(changes.map(Self::of_this_person).collect())
    }

    /// The target is the rows without a header. When they are all rows of a table, it
    /// remembers the keys, as in Excel. Without a change, each row is in its place already.
    ///
    /// Locked rows may be sorted if each keeps its lock: the sort has to take along
    /// all cells of the range and all that the lock reads, and no row from outside.
    pub(in crate::edits) fn sort(
        target: &Target<'_>,
        order: RowOrder,
        keys: &SortKeys,
        workbook: &dyn EditedWorkbook,
        given: &Permissions,
    ) -> Judged<Vec<Self>> {
        none_or(sort_problems(target, workbook, given))?;
        let moved = RowSort::new(&target.sheet_area(target.area), order).map(Change::Permute);
        let remembered = keys_in_table(target, keys, workbook);
        let changes = moved.into_iter().chain(remembered);
        Ok(changes.map(Self::of_this_person).collect())
    }
}

/// As in Excel, a cell stays open on a protected sheet when a cut empties it. Elsewhere it
/// becomes plain. The numbers of the styles are fixed, so somebody else who protects the
/// sheet meanwhile gets the same cells.
fn kept_locks(
    source: &EditedSheet,
    target: &EditedSheet,
    cut: Cut,
    workbook: &dyn EditedWorkbook,
) -> Option<Change> {
    workbook.sheet_protection(&source.sheet_id)?;
    let area = cut.source();
    let is_same_sheet = source.sheet_id == target.sheet_id;
    let is_emptied = |at| !(is_same_sheet && cut.target().contains(at));

    let kept = workbook.styles_when_emptied(&SheetArea {
        sheet_id: source.sheet_id.clone(),
        area,
    });
    let of_emptied = cells_of(area)
        .zip(kept)
        .map(|(at, style)| style.filter(|_| is_emptied(at)));
    let styles = StyleRuns::new(area, of_emptied)?;

    (!styles.changes_nothing()).then(|| Change::Styles {
        sheet: source.sheet_id.clone(),
        styles,
    })
}

fn keys_in_table(
    target: &Target<'_>,
    keys: &SortKeys,
    workbook: &dyn EditedWorkbook,
) -> Option<Change> {
    let sheet_id = &target.sheet.sheet_id;
    let tables = workbook.tables(sheet_id, &[target.area]);
    let table = tables.iter().find(|table| {
        let data = table.cells().data_rows();
        data.map(|rows| table.area.with_lines(rows)) == Some(target.area)
    })?;
    let sorted = table.sorted_by(keys).filter(|sorted| sorted != table)?;

    let put = ObjectChange::Put {
        scope: ObjectScope::Sheet(sheet_id.clone()),
        object: DocumentObject::Table(Box::new(sorted)),
    };
    ObjectChanges::new(vec![put]).map(|changes| Change::Document(changes.into()))
}

fn none_or(problems: Vec<Problem>) -> Judged<()> {
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// The last lines of a sheet that has as many as Excel allows, when an insert needs their
/// place.
fn lines_past_the_end(sheet: &EditedSheet, shift: LineShift) -> Option<Lines> {
    let LineShift::Insert(inserted) = shift else {
        return None;
    };
    let axis = inserted.axis();
    let own = sheet.cells.lines(axis);
    let first_without_place = axis.length().checked_sub(inserted.count())?;

    Lines::between(axis, first_without_place, own.last())
}

pub(super) fn shift_problems(
    sheet: &EditedSheet,
    shift: Shift,
    made_by: MadeBy,
    workbook: &dyn EditedWorkbook,
    given: &Permissions,
) -> Vec<Problem> {
    match shift {
        Shift::Lines(lines) => line_problems(sheet, lines, made_by, workbook, given),
        Shift::Part(part) => push_problems(sheet, part, workbook, given),
        Shift::Cut(cut) => cut_problems(sheet, sheet, cut, workbook, given),
    }
}

/// Only blank cells may be pushed off the end of the sheet.
fn lost_cells(lost: &Target<'_>, workbook: &dyn EditedWorkbook) -> Option<Problem> {
    let cells = lost.sheet_area(lost.area);
    if let Some(unknown) = workbook.cells_not_loaded(&cells) {
        return Some(not_loaded_problem(lost.reference(unknown)));
    }
    if workbook.has_nothing(&cells) {
        return None;
    }

    let reference = lost.reference(lost.area);
    let message = format!("{reference} isn't blank and would leave the sheet.");
    let problem = Problem::new(ProblemCode::OutsideSheet, message)
        .with_hint("Clear these cells first, or insert fewer.");
    Some(problem.at(reference))
}

fn line_problems(
    sheet: &EditedSheet,
    shift: LineShift,
    made_by: MadeBy,
    workbook: &dyn EditedWorkbook,
    given: &Permissions,
) -> Vec<Problem> {
    let refused = |shift| refused_on_sheet(sheet, action_of(shift), workbook);
    let on_sheet = refused(shift)
        // An undo takes back an edit that was allowed, and a redo makes it again.
        .filter(|_| made_by != MadeBy::Undo || refused(shift.reversed()).is_some());
    let mut problems: Vec<Problem> = match shift {
        // As in Excel: closed cells move along and stay closed.
        LineShift::Insert(_) => {
            let lost = lines_past_the_end(sheet, shift).and_then(|last| {
                let area = sheet.cells.with_lines(last);
                lost_cells(&Target { sheet, area }, workbook)
            });
            on_sheet.into_iter().chain(lost).collect()
        }
        LineShift::Remove(lines) => {
            let area = sheet.cells.with_lines(lines);
            let target = Target { sheet, area };
            // The person has inserted these lines, and a lock has nothing to protect in them.
            let removed = target.sheet_area(area);
            let is_own_and_blank = made_by == MadeBy::Undo
                && workbook.cells_not_loaded(&removed).is_none()
                && workbook.first_content(&removed).is_none();
            let closed = if is_own_and_blank {
                Vec::new()
            } else {
                closed_problems(&target, workbook, given)
            };
            on_sheet.into_iter().chain(closed).collect()
        }
        LineShift::Move(moved) => {
            let taken = sheet.cells.with_lines(moved.from());
            let lost = lost_locks(sheet, taken, workbook, given);
            on_sheet.into_iter().chain(lost).collect()
        }
    };

    let pivots = workbook.pivots(&sheet.sheet_id).into_iter();
    let torn = pivots.filter(|pivot| tears_pivot(shift, *pivot));
    problems.extend(torn.map(|area| {
        let cells = CalculatedCells::Pivot { id: None, area };
        fixed_problem(cells, sheet)
    }));
    problems
}

const fn action_of(shift: LineShift) -> SheetAction {
    match (shift, shift.axis()) {
        (LineShift::Insert(_), Axis::Row) => SheetAction::InsertRows,
        (LineShift::Insert(_), Axis::Column) => SheetAction::InsertColumns,
        (LineShift::Remove(_), Axis::Row) => SheetAction::DeleteRows,
        (LineShift::Remove(_), Axis::Column) => SheetAction::DeleteColumns,
        (LineShift::Move(_), Axis::Row | Axis::Column) => SheetAction::MoveLines,
    }
}

/// Spills aren't asked: Excel pushes cells beside and across one, and the spill then fills
/// its cells again from where its formula is.
fn push_problems(
    sheet: &EditedSheet,
    part: PartShift,
    workbook: &dyn EditedWorkbook,
    given: &Permissions,
) -> Vec<Problem> {
    // Behind the end of the sheet there is nothing to push.
    let pushed = cells_not_left_alone(sheet.cells, part);
    let held = pushed.into_iter().flat_map(|area| {
        let target = Target { sheet, area };
        let closed = closed_problems(&target, workbook, given).into_iter();
        closed.chain(pivot_problem(&target, workbook))
    });

    let lost = cells_pushed_off(sheet.cells, part)
        .and_then(|area| lost_cells(&Target { sheet, area }, workbook));

    let on_sheet = refused_on_sheet(sheet, SheetAction::PushCells, workbook);
    on_sheet.into_iter().chain(held).chain(lost).collect()
}

fn closed_problems(
    target: &Target<'_>,
    workbook: &dyn ProtectedWorkbook,
    given: &Permissions,
) -> Vec<Problem> {
    let refused = refused_content(target, workbook, given).into_iter();
    refused.map(|cells| cells.problem).collect()
}

/// As Excel: lines can come and go around a pivot, not inside of it. Excel also lets it go
/// or move with all of its lines. Here that is refused until the document holds the pivots:
/// one whose cells were deleted would fill them again.
fn tears_pivot(shift: LineShift, pivot: Area) -> bool {
    let is_taken_along = matches!(shift, LineShift::Move(moved)
        if moved.from().intersection(pivot.lines(shift.axis())).is_some());
    let mut parts = shift.split(pivot);
    let is_whole = parts.next().is_some_and(|(part, _)| part == pivot) && parts.next().is_none();

    is_taken_along || !is_whole
}

/// Excel lets a whole pivot be cut, and pushed aside in its full width or height. Here
/// both are refused until pivots follow their cells.
fn pivot_problem(target: &Target<'_>, workbook: &dyn EditedWorkbook) -> Option<Problem> {
    let pivot = workbook.fixed_cells(&target.sheet.sheet_id, &[target.area], false)?;
    Some(fixed_problem(pivot, target.sheet))
}

fn cells_pushed_off(whole_sheet: Area, part: PartShift) -> Option<Area> {
    let LineShift::Insert(inserted) = part.shift() else {
        return None;
    };
    let axis = inserted.axis();
    let last = whole_sheet.lines(axis).last();
    let first = (last + 1).saturating_sub(inserted.count());

    let lines = Lines::between(axis, first.max(inserted.first()), last)?;
    Some(whole_sheet.with_lines(lines).with_lines(part.across()))
}

/// Whole lines take their locks along, but only a lock can move with them: not a range
/// that is closed as a whole.
fn lost_locks(
    sheet: &EditedSheet,
    lines: Area,
    workbook: &dyn ProtectedWorkbook,
    given: &Permissions,
) -> Vec<Problem> {
    let formulas = workbook.formula_references();
    let ranges = closed_ranges(workbook, given, &sheet.sheet_id, &[lines]);

    let refused = ranges.iter().flat_map(|range| {
        let mut closed = closed_cells(workbook, &sheet.sheet_id, range, lines);
        closed.retain(|cells| !matches!(cells.reason, ClosedBy::Lock(_)));
        refused_by_reason(range, sheet, &closed, formulas)
    });
    refused.map(|cells| cells.problem).collect()
}

/// A cut must not part cells from the ones that say whether they are locked, also
/// if the caller may change them. Spills aren't asked: in Excel a cut of cells without
/// their formula leaves them where they are, and one with the formula takes all along.
pub(super) fn cut_problems(
    source: &EditedSheet,
    target: &EditedSheet,
    cut: Cut,
    workbook: &dyn EditedWorkbook,
    given: &Permissions,
) -> Vec<Problem> {
    let mut problems = Vec::new();
    for (sheet, area, is_pasted) in [(source, cut.source(), false), (target, cut.target(), true)] {
        let target = Target { sheet, area };
        problems.extend(closed_problems(&target, workbook, given));
        problems.extend(pivot_problem(&target, workbook));

        // Also ranges beside the cells: their locks can read these cells.
        for range in &workbook.protected_ranges(&sheet.sheet_id, &[sheet.cells]) {
            let on_sheet = RangeOnSheet::new(range, sheet, workbook);
            problems.extend(on_sheet.parted_by(area));
            problems.extend(if is_pasted {
                on_sheet.covered_by(area)
            } else {
                on_sheet.moved_aside(area, cut.target())
            });
        }
    }

    problems
}

pub(super) fn sort_problems(
    target: &Target<'_>,
    workbook: &dyn EditedWorkbook,
    given: &Permissions,
) -> Vec<Problem> {
    let Target { sheet, area } = *target;
    let mut problems = Vec::new();
    problems.extend(refused_on_sheet(sheet, SheetAction::Sort, workbook));
    problems.extend(locked_on_sheet(target, workbook).map(|cells| cells.problem));
    problems.extend(pivot_problem(target, workbook));
    // Excel can't change part of an array, also when all of it is among the rows.
    let spills = workbook.spills(&target.sheet_area(area)).into_iter();
    problems.extend(spills.map(|own| fixed_problem(CalculatedCells::Spill { area: own }, sheet)));

    for range in &closed_ranges(workbook, given, &sheet.sheet_id, &[area]) {
        let closed = closed_cells(workbook, &sheet.sheet_id, range, area);
        // Without a locked row, any order will do.
        if closed.is_empty() {
            continue;
        }

        let is_sortable = closed
            .iter()
            .all(|cells| matches!(cells.reason, ClosedBy::Lock(_)));
        if is_sortable {
            problems.extend(RangeOnSheet::new(range, sheet, workbook).unsorted_by(area));
        } else {
            let formulas = workbook.formula_references();
            let refused = refused_by_reason(range, sheet, &closed, formulas);
            problems.extend(refused.into_iter().map(|cells| cells.problem));
        }
    }

    problems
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
