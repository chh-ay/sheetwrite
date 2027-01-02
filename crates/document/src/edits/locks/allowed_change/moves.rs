//! What protected ranges say about changes that take cells away or give them new
//! places. They are made as a whole or not at all: no cell can be skipped.

use std::cell::OnceCell;

use sheetwrite_base::a1_notation::write_column_letters;
use sheetwrite_base::{Area, Axis, Cut, LineShift, Lines, PartShift, Shift};

use super::{AllowedChange, EditedObject};
use crate::address::A1Reference;
use crate::block_area::cells_not_left_alone;
use crate::change::row_sort::RowSort;
use crate::change::{Change, MoveChange};
use crate::edits::locks::closed_cells::{
    closed_cells, closed_ranges, lacks_permission, lock_references, locked_on_sheet,
    refused_content, refused_on_sheet, Asked, ClosedBy,
};
use crate::edits::problems::{fixed_problem, not_loaded_problem, refused_by_reason, RefusedCells};
use crate::edits::target::Target;
use crate::edits::workbook::{CalculatedCells, EditedSheet, EditedWorkbook, ProtectedWorkbook};
use crate::formula::EndFromCell;
use crate::ids::ObjectScope;
use crate::moved_cells::{LeftBehind, MovedCells};
use crate::object::patch::ObjectPatch;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::problem::{Problem, ProblemCode, ProblemObject};
use crate::protected_range::ProtectedRange;
use crate::sheet_protection::SheetAction;
use crate::sort_keys::SortKeys;
use crate::sorted_rows::RowOrder;
use crate::undo_step::already_closed::Closer;

/// `Err` says why the cells have to stay where they are.
pub(in crate::edits) type Judged<T> = Result<T, Vec<Problem>>;

/// Whole lines are cut as far as the sheets store cells. The locks are asked about all of
/// them, so that the answer doesn't depend on how much is stored.
#[derive(Clone, Copy)]
pub(in crate::edits) struct CutLines {
    pub(in crate::edits) named: Cut,
    /// Inside `named`.
    pub(in crate::edits) made: Cut,
}

impl AllowedChange {
    /// More than one change when an insert makes blank lines fall off the end of the sheet.
    pub(in crate::edits) fn shift(
        sheet: &EditedSheet,
        shift: Shift,
        workbook: &dyn EditedWorkbook,
        asked: &Asked<'_>,
    ) -> Judged<Vec<Self>> {
        none_or(refused_shift(sheet, shift, workbook, asked))?;

        let past_the_end = match shift {
            // Blank lines that aren't stored fall off by themselves.
            Shift::Lines(lines) => lines_past_the_end(sheet.stored, lines),
            Shift::Part(_) | Shift::Cut(_) => None,
        };
        let fallen_off = past_the_end.map(|lines| Shift::Lines(LineShift::Remove(lines)));
        let shifts = fallen_off.into_iter().chain([shift]);
        let change = |shift| {
            Self::of_this_person(Change::Move(MoveChange::Shift {
                sheet: sheet.sheet_id.clone(),
                shift,
            }))
        };
        Ok(shifts.map(change).collect())
    }

    /// Also for a cut inside of one sheet.
    pub(in crate::edits) fn cut_to_sheet(
        source: &EditedSheet,
        target: &EditedSheet,
        CutLines { named, made }: CutLines,
        workbook: &dyn EditedWorkbook,
        asked: &Asked<'_>,
    ) -> Judged<Self> {
        let from = Target {
            sheet: source,
            area: named.source(),
        };
        let to = Target {
            sheet: target,
            area: named.target(),
        };
        none_or(refused_cut(&from, &to, workbook, asked).on_both_sheets())?;
        let change = MoveChange::cut_between(&source.sheet_id, &target.sheet_id, made).into();
        Ok(Self::of_this_person(change))
    }

    /// The target is the rows without a header. When they are all rows of a table, it
    /// remembers the keys, as in Excel. Without a change, each row is in its place already.
    /// `named` has the target and the blank rows of whole columns below it.
    ///
    /// Locked rows may be sorted if each keeps its lock: the sort has to take along
    /// all cells of the range and all that the lock reads, and no row from outside.
    pub(in crate::edits) fn sort(
        target: &Target<'_>,
        named: Area,
        order: RowOrder,
        keys: &SortKeys,
        workbook: &dyn EditedWorkbook,
        asked: &Asked<'_>,
    ) -> Judged<Vec<Self>> {
        let sheet = target.sheet;
        none_or(refused_sort(
            &Target { sheet, area: named },
            workbook,
            asked,
        ))?;
        let moved = RowSort::new(&target.sheet_area(target.area), order)
            .map(|sort| Change::from(MoveChange::Permute(sort)));
        let remembered = keys_in_table(target, keys, workbook);
        let changes = moved.into_iter().chain(remembered);
        Ok(changes.map(Self::of_this_person).collect())
    }
}

/// Only the keys are written: somebody else can have renamed the table when this is undone.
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

    let scope = ObjectScope::Sheet(sheet_id.clone());
    let before = DocumentObject::Table(Box::new((*table).clone()));
    let after = DocumentObject::Table(Box::new(sorted));
    let patch = ObjectPatch::between(scope.clone(), &before, after.into())?;
    let changed = EditedObject::Changed { before, patch };
    Some(Change::Document(changed.into_changes(scope)))
}

fn none_or(refused: Vec<RefusedCells>) -> Judged<()> {
    if refused.is_empty() {
        Ok(())
    } else {
        Err(refused.into_iter().map(|cells| cells.problem).collect())
    }
}

/// The last lines of `cells` that an insert pushes past Excel's last line.
pub(super) fn lines_past_the_end(cells: Area, shift: LineShift) -> Option<Lines> {
    let LineShift::Insert(inserted) = shift else {
        return None;
    };
    let axis = inserted.axis();
    let own = cells.lines(axis);
    let first_without_place = axis.length().checked_sub(inserted.count())?;

    Lines::between(axis, first_without_place, own.last())
}

pub(super) fn refused_shift(
    sheet: &EditedSheet,
    shift: Shift,
    workbook: &dyn EditedWorkbook,
    asked: &Asked<'_>,
) -> Vec<RefusedCells> {
    match shift {
        Shift::Lines(lines) => refused_lines(sheet, lines, workbook, asked),
        Shift::Part(part) => refused_push(sheet, part, workbook, asked),
        Shift::Cut(cut) => {
            let [from, to] = [cut.source(), cut.target()].map(|area| Target { sheet, area });
            refused_cut(&from, &to, workbook, asked).on_both_sheets()
        }
    }
}

/// Only blank cells may be pushed off the end of the sheet.
fn lost_cells(lost: &Target<'_>, workbook: &dyn EditedWorkbook) -> Option<RefusedCells> {
    let refused = |problem| RefusedCells {
        problem,
        areas: vec![lost.area],
        closer: Closer::EndOfSheet,
    };
    let cells = lost.sheet_area(lost.area);
    if let Some(unknown) = workbook.cells_not_loaded(&cells) {
        return Some(refused(not_loaded_problem(lost.reference(unknown))));
    }
    if workbook.has_nothing(&cells) {
        return None;
    }

    let reference = lost.reference(lost.area);
    let message = format!("{reference} isn't blank and would leave the sheet.");
    let problem = Problem::new(ProblemCode::OutsideSheet, message)
        .with_hint("Clear these cells first, or insert fewer.");
    Some(refused(problem.at(reference)))
}

fn refused_lines(
    sheet: &EditedSheet,
    shift: LineShift,
    workbook: &dyn EditedWorkbook,
    asked: &Asked<'_>,
) -> Vec<RefusedCells> {
    let on_sheet = refused_on_sheet(sheet, action_of(shift), workbook, asked);
    let mut refused: Vec<_> = on_sheet.into_iter().collect();
    match shift {
        // As in Excel: closed cells move along and stay closed.
        LineShift::Insert(_) => {
            // Also where nothing is stored: a note can lie on any cell.
            refused.extend(lines_past_the_end(sheet.whole, shift).and_then(|last| {
                let area = sheet.whole.with_lines(last);
                lost_cells(&Target { sheet, area }, workbook)
            }));
        }
        LineShift::Remove(lines) => {
            let area = sheet.whole.with_lines(lines);
            refused.extend(refused_content(sheet, &[area], workbook, asked));
        }
        LineShift::Move(moved) => {
            let taken = sheet.whole.with_lines(moved.from());
            refused.extend(lost_locks(sheet, taken, workbook, asked));
        }
    }

    let pivots = workbook.pivots(&sheet.sheet_id).into_iter();
    let torn = pivots.filter(|pivot| tears_pivot(shift, *pivot));
    refused.extend(torn.filter_map(|area| refused_pivot(sheet, area, vec![area], asked)));
    refused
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
fn refused_push(
    sheet: &EditedSheet,
    part: PartShift,
    workbook: &dyn EditedWorkbook,
    asked: &Asked<'_>,
) -> Vec<RefusedCells> {
    let on_sheet = refused_on_sheet(sheet, SheetAction::PushCells, workbook, asked);
    let mut refused: Vec<_> = on_sheet.into_iter().collect();
    // Also where nothing is stored: a closed cell can be blank, and a note can lie on any cell.
    if let Some(area) = cells_not_left_alone(sheet.whole, part) {
        refused.extend(refused_content(sheet, &[area], workbook, asked));
        refused.extend(refused_pivots(sheet, &[area], workbook, asked));
        let moved =
            MovedCells::on_sheet(&sheet.sheet_id, Shift::Part(part)).ending_at(sheet.whole.last());
        refused.extend(refused_ranges(sheet, area, &moved, workbook, asked));
    }

    let off = cells_pushed_off(sheet.whole, part);
    refused.extend(off.and_then(|area| lost_cells(&Target { sheet, area }, workbook)));
    refused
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

/// The cells that pivots fill. Excel lets a whole pivot be cut, and pushed aside in its full
/// width or height. Here both are refused until pivots follow their cells.
pub(super) fn refused_pivots(
    sheet: &EditedSheet,
    areas: &[Area],
    workbook: &dyn EditedWorkbook,
    asked: &Asked<'_>,
) -> Vec<RefusedCells> {
    let pivots = workbook.pivots(&sheet.sheet_id).into_iter();
    let refused = pivots.filter_map(|pivot| {
        let filled = areas.iter().filter_map(|&area| pivot.intersection(area));
        refused_pivot(sheet, pivot, filled.collect(), asked)
    });
    refused.collect()
}

fn refused_pivot(
    sheet: &EditedSheet,
    pivot: Area,
    filled: Vec<Area>,
    asked: &Asked<'_>,
) -> Option<RefusedCells> {
    let areas = asked.closed_since(&Closer::Pivot, &sheet.sheet_id, filled);
    (!areas.is_empty()).then(|| RefusedCells {
        problem: fixed_problem(
            CalculatedCells::Pivot {
                id: None,
                area: pivot,
            },
            sheet,
        ),
        areas,
        closer: Closer::Pivot,
    })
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
    asked: &Asked<'_>,
) -> Vec<RefusedCells> {
    let formulas = workbook.formula_references();
    let ranges = closed_ranges(workbook, asked, &sheet.sheet_id, &[lines]);

    let refused = ranges.iter().flat_map(|range| {
        let mut closed = closed_cells(workbook, &sheet.sheet_id, range, &[lines], asked);
        closed.retain(|cells| !matches!(cells.reason, ClosedBy::Lock(_)));
        refused_by_reason(range, sheet, &closed, formulas)
    });
    refused.collect()
}

/// What stops a cut, for each of its sheets.
pub(super) struct RefusedCut {
    pub(super) at_source: Vec<RefusedCells>,
    pub(super) at_target: Vec<RefusedCells>,
}

impl RefusedCut {
    fn on_both_sheets(self) -> Vec<RefusedCells> {
        self.at_source.into_iter().chain(self.at_target).collect()
    }
}

/// The protected ranges that would go along with the `taken` cells: only with their
/// permission, and only with the cells that say what they lock.
fn refused_ranges(
    sheet: &EditedSheet,
    taken: Area,
    moved: &MovedCells<'_>,
    workbook: &dyn EditedWorkbook,
    asked: &Asked<'_>,
) -> Vec<RefusedCells> {
    let sheet_id = &sheet.sheet_id;
    let ranges = workbook.protected_ranges(sheet_id, &[taken]);
    let going = ranges.iter().filter(|range| {
        let closer = Closer::PartOfRange(range.id.clone());
        moved.adjusts_range(sheet_id, &range.areas)
            && !asked
                .closed_since(&closer, sheet_id, vec![taken])
                .is_empty()
    });
    let refused = going.filter_map(|range| {
        let on_sheet = RangeOnSheet::new(range, sheet, workbook);
        let reason = if lacks_permission(range, workbook, asked) {
            // Without a lock, all its cells are closed and refuse the edit already.
            let has_lock = range.locked_when.is_some();
            has_lock.then(|| on_sheet.moved_problem(taken))
        } else {
            on_sheet.parted_by(taken)
        };
        reason.map(|problem| RefusedCells {
            problem,
            areas: vec![taken],
            closer: Closer::PartOfRange(range.id.clone()),
        })
    });
    refused.collect()
}

/// Spills aren't asked: in Excel a cut of cells without their formula leaves them where they
/// are, and one with the formula takes all along.
pub(super) fn refused_cut(
    source: &Target<'_>,
    target: &Target<'_>,
    workbook: &dyn EditedWorkbook,
    asked: &Asked<'_>,
) -> RefusedCut {
    let [mut at_source, at_target] = [source, target].map(|cells| {
        let Target { sheet, area } = *cells;
        let mut refused = refused_content(sheet, &[area], workbook, asked);
        refused.extend(refused_pivots(sheet, &[area], workbook, asked));
        refused
    });
    if let Some(cut) = Cut::new(source.area, target.area.first()) {
        let moved = MovedCells::cut(&source.sheet.sheet_id, &target.sheet.sheet_id, cut);
        at_source.extend(refused_ranges(
            source.sheet,
            source.area,
            &moved,
            workbook,
            asked,
        ));
    }

    RefusedCut {
        at_source,
        at_target,
    }
}

pub(super) fn refused_sort(
    target: &Target<'_>,
    workbook: &dyn EditedWorkbook,
    asked: &Asked<'_>,
) -> Vec<RefusedCells> {
    let Target { sheet, area } = *target;
    let mut refused = Vec::new();
    refused.extend(refused_on_sheet(sheet, SheetAction::Sort, workbook, asked));
    refused.extend(locked_on_sheet(sheet, &[area], workbook, asked));
    refused.extend(refused_pivots(sheet, &[area], workbook, asked));
    // Excel can't change part of an array, also when all of it is among the rows.
    for own in workbook.spills(&target.sheet_area(area)) {
        let areas = asked.closed_since(&Closer::Spill, &sheet.sheet_id, vec![own]);
        if !areas.is_empty() {
            refused.push(RefusedCells {
                problem: fixed_problem(CalculatedCells::Spill { area: own }, sheet),
                areas,
                closer: Closer::Spill,
            });
        }
    }

    // Looked up once for all ranges.
    let states = OnceCell::new();
    for range in &closed_ranges(workbook, asked, &sheet.sheet_id, &[area]) {
        let closed = closed_cells(workbook, &sheet.sheet_id, range, &[area], asked);
        // Without a locked row, any order will do.
        if closed.is_empty() {
            continue;
        }

        let is_sortable = closed
            .iter()
            .all(|cells| matches!(cells.reason, ClosedBy::Lock(_)));
        if is_sortable {
            let areas: Vec<Area> = closed.iter().map(|cells| cells.area).collect();
            let problems = RangeOnSheet::new(range, sheet, workbook).unsorted_by(area, workbook);
            refused.extend(problems.into_iter().map(|problem| RefusedCells {
                problem,
                areas: areas.clone(),
                closer: Closer::Range(range.id.clone()),
            }));
        } else if !holds_only(
            states.get_or_init(|| columns_of_states(area, sheet, workbook)),
            range,
            area,
        ) {
            let formulas = workbook.formula_references();
            refused.extend(refused_by_reason(range, sheet, &closed, formulas));
        }
    }

    refused
}

/// The columns that only say which of the sorted rows a range locks. They may be closed to
/// whoever sorts: each cell stays beside its row.
fn columns_of_states(
    sorted: Area,
    sheet: &EditedSheet,
    workbook: &dyn ProtectedWorkbook,
) -> Vec<Lines> {
    let ranges = workbook.protected_ranges(&sheet.sheet_id, &[sorted]);
    let mut columns = Vec::new();
    for range in &ranges {
        let rows = RangeOnSheet::new(range, sheet, workbook);
        if !rows.unsorted_by(sorted, workbook).is_empty() {
            continue;
        }
        let read = rows.read_beside.into_iter();
        for lines in read.filter(|lines| lines.axis() == Axis::Column) {
            if !columns.contains(&lines) {
                columns.push(lines);
            }
        }
    }
    columns
}

/// Whether the range has all sorted rows, and only cells of these columns among them.
fn holds_only(columns: &[Lines], range: &ProtectedRange, sorted: Area) -> bool {
    let own = range.areas.as_slice().iter();
    own.filter(|area| area.intersects(sorted)).all(|area| {
        let held = area.lines(Axis::Column);
        area.lines(Axis::Row).covers(sorted.lines(Axis::Row))
            && columns.iter().any(|lines| lines.covers(held))
    })
}

/// A protected range and the lines that its lock reads.
struct RangeOnSheet<'w> {
    range: &'w ProtectedRange,
    sheet: &'w EditedSheet,
    /// Columns that are read in the row of each cell, or rows that are read in its
    /// column.
    read_beside: Vec<Lines>,
}

impl<'w> RangeOnSheet<'w> {
    fn new(
        range: &'w ProtectedRange,
        sheet: &'w EditedSheet,
        workbook: &dyn ProtectedWorkbook,
    ) -> Self {
        let first_cell = range.areas.first_cell();
        let mut read_beside = Vec::new();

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
            }
            if is_relative(reference.columns) {
                read_beside.push(read.lines(Axis::Row));
            }
        }

        Self {
            range,
            sheet,
            read_beside,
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

    /// Whether taking `cells` leaves a part of a row, or of a column, behind. The document
    /// refuses that, too, but doesn't say which lines.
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

    fn moved_problem(&self, cells: Area) -> Problem {
        self.problem(
            cells,
            format!(
                "All of {} would move, and only somebody with its permission can do that.",
                self.name()
            ),
            "Move a part of its cells, or ask who protected them.",
        )
    }

    /// Why a locked row would lose its lock in a sort of `cells`, or wouldn't stay whole. A sort
    /// that leaves out a part of it could mix two locked rows, and no cell would open.
    fn unsorted_by(&self, cells: Area, workbook: &dyn ProtectedWorkbook) -> Vec<Problem> {
        let mut problems = Vec::new();
        let areas = self.range.areas.as_slice().iter().copied();
        let own: Vec<Area> = areas.filter(|area| area.intersects(cells)).collect();

        let needed = own.iter().map(|area| area.lines(Axis::Column));
        let parted = needed.filter(|columns| !cells.lines(Axis::Column).covers(*columns));
        let locks = self.range.locked_when.iter();
        let references = locks.flat_map(|lock| lock_references(workbook, self.range, lock));
        let first_cell = self.range.areas.first_cell();
        let left_behind = references.filter_map(|reference| {
            LeftBehind::by_sort(&self.sheet.sheet_id, cells, first_cell, &reference)
        });
        for left in parted.map(LeftBehind::Columns).chain(left_behind) {
            problems.push(self.left_behind_problem(cells, left));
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

        problems
    }

    fn left_behind_problem(&self, sorted: Area, left: LeftBehind) -> Problem {
        let name = self.name();
        match left {
            LeftBehind::Columns(columns) => self.problem(
                sorted,
                format!(
                    "The sort leaves out a part of {}, which belongs to the locked rows of {name}.",
                    name_of(columns)
                ),
                "Sort the whole rows.",
            ),
            LeftBehind::SortedCells(read) => {
                let place = A1Reference::new(Some(&self.sheet.name), read);
                self.problem(
                    read,
                    format!("{place} says which cells {name} locks, so it can't be sorted."),
                    "Leave its row out of the sort.",
                )
            }
            LeftBehind::OtherSheet => self.problem(
                sorted,
                format!("Another sheet says which rows {name} locks, and it isn't sorted along."),
                "Sort only rows that aren't locked.",
            ),
            LeftBehind::GrowingRange => self.problem(
                sorted,
                format!(
                    "The lock of {name} reads all rows down to that of the cell, so a sort would \
                     change what it says."
                ),
                "Sort only rows that aren't locked.",
            ),
        }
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
