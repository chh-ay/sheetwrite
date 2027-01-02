//! What protected ranges and protected sheets close to the caller.

use std::iter::repeat;

use sheetwrite_base::{Area, Axis, Lines};

use crate::address::A1Reference;
use crate::block_area::cells_of;
use crate::change::on_sheet;
use crate::edits::apply::Permissions;
use crate::edits::open_cells::open_cells;
use crate::edits::problems::{
    changed_locks_problem, locked_by_format_problem, refused_by_reason, sheet_problem, RefusedCells,
};
use crate::edits::workbook::{
    EditedSheet, LockReads, LockState, ProtectedWorkbook, UndoableWorkbook,
};
use crate::formula::{EndFromCell, Formula, ReferenceFromCell};
use crate::ids::SheetId;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::problem::{Problem, ProblemCode, ProblemObject};
use crate::protected_range::ProtectedRange;
use crate::sheet_protection::SheetAction;
use crate::short_text::KeptText;
use crate::style::Style;
use crate::style_runs::StyleRuns;
use crate::undo_step::already_closed::{AlreadyClosed, Closer};

/// For whom the locks are asked, and what they said before.
#[derive(Clone, Copy)]
pub(in crate::edits) struct Asked<'a> {
    /// For this call, besides the permissions of the workbook.
    given: &'a Permissions,
    already: Option<&'a AlreadyClosed>,
}

impl<'a> Asked<'a> {
    pub(in crate::edits) const fn for_edit(given: &'a Permissions) -> Self {
        Self {
            given,
            already: None,
        }
    }

    pub(in crate::edits) const fn for_undo(
        given: &'a Permissions,
        already: &'a AlreadyClosed,
    ) -> Self {
        Self {
            given,
            already: Some(already),
        }
    }

    /// Those of the cells that somebody else's content closes now, whatever the edit had closed.
    fn closed_by_others(
        &self,
        sheet_id: &SheetId,
        cells: Area,
        lock: &[ReferenceFromCell],
    ) -> Vec<Area> {
        self.already.map_or_else(Vec::new, |already| {
            already.closed_by_others(sheet_id, cells, lock)
        })
    }

    /// The parts of the areas that count. For an undo, those that were closed right after
    /// its edit don't.
    pub(in crate::edits) fn closed_since(
        &self,
        closer: &Closer,
        sheet_id: &SheetId,
        areas: Vec<Area>,
    ) -> Vec<Area> {
        match self.already {
            Some(already) => already.others_of(closer, sheet_id, &areas),
            None => areas,
        }
    }
}

/// Cells that lie together and are closed for the same reason.
pub(in crate::edits) struct ClosedCells {
    pub(in crate::edits) area: Area,
    pub(in crate::edits) reason: ClosedBy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::edits) enum ClosedBy {
    /// The range has no lock, so it closes all its cells.
    Range,
    Lock(LockState),
    /// Nobody can tell which cells the lock reads, so an edit could part a cell
    /// from what locks it.
    LockOfUnknownCells,
    /// The lock reads other rows or columns than those of the cell. What it says
    /// for one row could then be about another.
    LockOfOtherLines,
}

impl ClosedBy {
    pub(in crate::edits) const fn code(self) -> ProblemCode {
        match self {
            Self::Range => ProblemCode::Protected,
            Self::Lock(LockState::NotLoaded) => ProblemCode::NotLoaded,
            Self::Lock(
                LockState::Open | LockState::Locked | LockState::Text | LockState::Error(_),
            )
            | Self::LockOfUnknownCells
            | Self::LockOfOtherLines => ProblemCode::Locked,
        }
    }
}

/// Why a sheet that is protected as a whole doesn't allow this.
pub(in crate::edits) fn refused_on_sheet(
    sheet: &EditedSheet,
    action: SheetAction,
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
) -> Option<RefusedCells> {
    let protection = workbook.sheet_protection(&sheet.sheet_id)?;
    if protection.allows(action) {
        return None;
    }

    let closer = Closer::ForbiddenAction(action);
    let areas = asked.closed_since(&closer, &sheet.sheet_id, vec![sheet.whole]);
    (!areas.is_empty()).then(|| RefusedCells {
        problem: sheet_problem(sheet, action),
        areas,
        closer,
    })
}

/// The cells of the areas whose content the caller may not change, by range and reason.
pub(in crate::edits) fn refused_content(
    sheet: &EditedSheet,
    areas: &[Area],
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
) -> Vec<RefusedCells> {
    if !workbook.closes_cells() {
        return Vec::new();
    }
    let mut refused = refused_by_ranges(sheet, areas, workbook, asked);
    refused.extend(locked_on_sheet(sheet, areas, workbook, asked));
    refused
}

/// The cells of the areas that a protected sheet locks.
pub(in crate::edits) fn locked_on_sheet(
    sheet: &EditedSheet,
    areas: &[Area],
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
) -> Option<RefusedCells> {
    let sheet_id = &sheet.sheet_id;
    workbook.sheet_protection(sheet_id)?;
    let locked = areas
        .iter()
        .flat_map(|&area| workbook.locked_by_format(&on_sheet(sheet_id, area)));
    let since = asked.closed_since(&Closer::ProtectedSheet, sheet_id, locked.collect());
    locked_by_format_problem(sheet, since)
}

/// What somebody wants for the format of cells.
#[derive(Clone, Copy)]
pub(in crate::edits) enum FormatWish<'s> {
    Clear,
    Change(&'s Style),
    /// Another format in which each cell stays as locked as it is.
    KeepsLocks,
}

/// The cells of the areas whose format the caller may not change. As in Excel, a
/// protected sheet lets nobody change what locks a cell, and lets anybody clear the format
/// of cells that aren't locked. They are locked then.
pub(in crate::edits) fn refused_formats(
    sheet: &EditedSheet,
    areas: &[Area],
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
    wish: FormatWish<'_>,
) -> Vec<RefusedCells> {
    if !workbook.closes_cells() {
        return Vec::new();
    }
    let mut refused = refused_by_ranges(sheet, areas, workbook, asked);
    if matches!(wish, FormatWish::Clear) {
        refused.extend(locked_on_sheet(sheet, areas, workbook, asked));
        return refused;
    }

    let forbidden = refused_on_sheet(sheet, SheetAction::FormatCells, workbook, asked);
    if let Some(on_sheet) = forbidden {
        let of_each = areas.iter().map(|&area| RefusedCells {
            problem: on_sheet
                .problem
                .clone()
                .at(A1Reference::new(Some(&sheet.name), area)),
            areas: vec![area],
            closer: on_sheet.closer.clone(),
        });
        refused.extend(of_each);
        return refused;
    }

    if let FormatWish::Change(style) = wish {
        refused.extend(changed_locks(sheet, areas, workbook, style));
    }
    refused
}

/// The cells of a protected sheet that the style would lock or unlock.
fn changed_locks(
    sheet: &EditedSheet,
    areas: &[Area],
    workbook: &dyn ProtectedWorkbook,
    style: &Style,
) -> Option<RefusedCells> {
    workbook.sheet_protection(&sheet.sheet_id)?;
    let locked_in = |area| workbook.locked_by_format(&on_sheet(&sheet.sheet_id, area));
    let changed = areas.iter().flat_map(|&area| {
        match (style.protection.formula_hidden, style.protection.locked) {
            (Some(_), _) => vec![area],
            (None, Some(false)) => locked_in(area),
            (None, Some(true)) => open_cells(area, &locked_in(area)),
            (None, None) => Vec::new(),
        }
    });
    changed_locks_problem(sheet, changed.collect())
}

/// The cells of a protected sheet that an undo would unlock, or whose formula it would show.
/// What its own edit had locked may come back.
pub(in crate::edits) fn less_protected(
    sheet: &EditedSheet,
    styles: &[&StyleRuns],
    workbook: &impl UndoableWorkbook,
    asked: &Asked<'_>,
) -> Option<RefusedCells> {
    let sheet_id = &sheet.sheet_id;
    workbook.sheet_protection(sheet_id)?;
    let weaker = styles
        .iter()
        .flat_map(|given| workbook.less_protected_by(sheet_id, given));
    let since = asked.closed_since(&Closer::ProtectedSheet, sheet_id, weaker.collect());
    changed_locks_problem(sheet, since)
}

fn refused_by_ranges(
    sheet: &EditedSheet,
    areas: &[Area],
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
) -> Vec<RefusedCells> {
    let formulas = workbook.formula_references();
    let sheet_id = &sheet.sheet_id;

    closed_ranges(workbook, asked, sheet_id, areas)
        .iter()
        .flat_map(|range| {
            let closed = closed_cells(workbook, sheet_id, range, areas, asked);
            refused_by_reason(range, sheet, &closed, formulas)
        })
        .collect()
}

/// The ranges on the areas that the caller has no permission for, neither from the
/// workbook nor `given` for this call.
pub(in crate::edits) fn closed_ranges(
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
    sheet_id: &SheetId,
    areas: &[Area],
) -> Vec<ProtectedRange> {
    let mut ranges = workbook.protected_ranges(sheet_id, areas);
    ranges.retain(|range| lacks_permission(range, workbook, asked));

    ranges
}

/// A range without a permission is closed to everyone.
pub(in crate::edits) fn lacks_permission(
    range: &ProtectedRange,
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
) -> bool {
    let permission = range.permission.as_ref();
    permission.is_none_or(|needed| is_missing(needed, workbook, asked))
}

fn is_missing(needed: &KeptText, workbook: &dyn ProtectedWorkbook, asked: &Asked<'_>) -> bool {
    !workbook.permissions().contains(needed) && !asked.given.contains(needed)
}

/// Why the caller may not change or remove this object: a protected range with a permission
/// needs it. Without one, everyone may. `None` for any other object.
pub(in crate::edits) fn refused_range(
    object: &DocumentObject,
    sheet_id: &SheetId,
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
) -> Option<RefusedCells> {
    let DocumentObject::ProtectedRange(range) = object else {
        return None;
    };

    let needed = range.permission.as_ref()?;
    if !is_missing(needed, workbook, asked) {
        return None;
    }

    let closer = Closer::PermissionOf(range.id.clone());
    let areas = asked.closed_since(&closer, sheet_id, range.areas.as_slice().to_vec());
    let message = "The protected range can only be changed with its permission.";
    let problem = Problem::new(ProblemCode::Protected, message)
        .with_hint("Add the range's permission to those of the workbook.")
        .about(ProblemObject {
            object_type: ObjectType::ProtectedRange,
            id: range.id.clone(),
            name: range.label.as_ref().map(|label| label.as_str().to_owned()),
        });
    (!areas.is_empty()).then_some(RefusedCells {
        problem,
        areas,
        closer,
    })
}

/// The cells of the areas that the range closes, as they are now. Ask once for all areas:
/// what the lock reads is looked up once for each call.
pub(in crate::edits) fn closed_cells(
    workbook: &dyn ProtectedWorkbook,
    sheet_id: &SheetId,
    range: &ProtectedRange,
    areas: &[Area],
    asked: &Asked<'_>,
) -> Vec<ClosedCells> {
    let closer = Closer::Range(range.id.clone());
    let closed = closed_cells_now(workbook, sheet_id, range, areas).into_iter();
    let lock = range
        .locked_when
        .as_ref()
        .filter(|_| asked.already.is_some());
    let read = lock.map_or_else(Vec::new, |own| lock_references(workbook, range, own));
    let since = closed.flat_map(|ClosedCells { area, reason }| {
        let mut left = asked.closed_since(&closer, sheet_id, vec![area]);
        for own in area.without_all(&left) {
            left.extend(asked.closed_by_others(sheet_id, own, &read));
        }
        left.into_iter()
            .map(move |area| ClosedCells { area, reason })
    });
    since.collect()
}

fn closed_cells_now(
    workbook: &dyn ProtectedWorkbook,
    sheet_id: &SheetId,
    range: &ProtectedRange,
    areas: &[Area],
) -> Vec<ClosedCells> {
    let places = areas.iter().flat_map(|&area| {
        let own = range.areas.as_slice().iter();
        own.filter_map(move |cells| cells.intersection(area))
    });
    let LockOfEachCell {
        lock,
        references,
        is_same_across_row,
    } = match lock_of_each_cell(workbook, range) {
        Err(reason) => {
            let closed = places.map(|place| ClosedCells {
                area: place,
                reason,
            });
            return closed.collect();
        }
        Ok(found) => found,
    };

    let first_cell = range.areas.first_cell();
    // Every cell of a row that says the same for all, and behind the stored cells of all
    // sheets every line: the lock reads the same there.
    let speaks_from = [
        reads_one_row(&references).then(|| workbook.first_blank_line(Axis::Row)),
        if is_same_across_row {
            Some(0)
        } else {
            reads_one_column(&references).then(|| workbook.first_blank_line(Axis::Column))
        },
    ];
    places
        .flat_map(|place| {
            let read = [Axis::Row, Axis::Column].into_iter().zip(speaks_from).fold(
                place,
                |area, (axis, from)| {
                    let lines = place.lines(axis);
                    let place_end = lines.last();
                    let last = from.map_or(place_end, |line| line.clamp(lines.first(), place_end));
                    Lines::between(axis, lines.first(), last)
                        .map_or(area, |some| area.with_lines(some))
                },
            );

            let states = workbook.lock_states(sheet_id, lock, first_cell, read);
            let mut closed = locked_runs(read, &states);
            for run in &mut closed {
                run.area = said_for_all(run.area, read, place);
            }
            closed
        })
        .collect()
}

/// `run` with the lines of `place` for which the last ones of `asked` speak.
fn said_for_all(run: Area, asked: Area, place: Area) -> Area {
    [Axis::Row, Axis::Column]
        .into_iter()
        .fold(run, |area, axis| {
            let lines = run.lines(axis);
            if lines.last() != asked.lines(axis).last() {
                return area;
            }
            Lines::between(axis, lines.first(), place.lines(axis).last())
                .map_or(area, |all| area.with_lines(all))
        })
}

pub(in crate::edits) struct LockOfEachCell<'r> {
    lock: &'r Formula,
    /// What it reads, as seen from the cell.
    pub(in crate::edits) references: Vec<ReferenceFromCell>,
    is_same_across_row: bool,
}

/// The lock that says for each cell whether it is closed, or why all of them are.
pub(in crate::edits) fn lock_of_each_cell<'r>(
    workbook: &dyn ProtectedWorkbook,
    range: &'r ProtectedRange,
) -> Result<LockOfEachCell<'r>, ClosedBy> {
    let lock = range.locked_when.as_ref().ok_or(ClosedBy::Range)?;
    let LockReads {
        names_all,
        is_same_across_row,
    } = workbook.lock_reads(lock);
    if !names_all {
        return Err(ClosedBy::LockOfUnknownCells);
    }

    let references = lock_references(workbook, range, lock);
    if references.iter().any(reads_other_lines) {
        return Err(ClosedBy::LockOfOtherLines);
    }

    Ok(LockOfEachCell {
        lock,
        references,
        is_same_across_row,
    })
}

/// Whether each reference stays in the cell's own row or in rows that are the same for all
/// cells. `$A$1:$A5` in row 5 doesn't: it grows with the row, and so does the count of its
/// blank cells.
fn reads_one_row(references: &[ReferenceFromCell]) -> bool {
    references
        .iter()
        .all(|reference| goes_along(&reference.rows))
}

fn reads_one_column(references: &[ReferenceFromCell]) -> bool {
    references
        .iter()
        .all(|reference| goes_along(&reference.columns))
}

fn goes_along(ends: &[EndFromCell]) -> bool {
    let mut own = ends.iter().map(|end| end.distance().is_some());
    let first = own.next();
    own.all(|one| Some(one) == first)
}

/// What the lock reads, as seen from each cell. Not all of it when the workbook
/// says that the lock doesn't name all.
pub(in crate::edits) fn lock_references(
    workbook: &dyn ProtectedWorkbook,
    range: &ProtectedRange,
    lock: &Formula,
) -> Vec<ReferenceFromCell> {
    workbook
        .formula_references()
        .references_from(lock, range.areas.first_cell())
}

fn reads_other_lines(reference: &ReferenceFromCell) -> bool {
    let ends = [reference.rows, reference.columns].into_iter().flatten();
    ends.filter_map(EndFromCell::distance)
        .any(|distance| distance != 0)
}

/// `states` go down each column of `asked`. A cell without one is locked: what
/// nobody answered must not open a cell.
fn locked_runs(asked: Area, states: &[LockState]) -> Vec<ClosedCells> {
    let answers = states.iter().copied().chain(repeat(LockState::Locked));
    let mut runs: Vec<ClosedCells> = Vec::new();

    for (at, state) in cells_of(asked).zip(answers) {
        if state == LockState::Open {
            continue;
        }

        let reason = ClosedBy::Lock(state);
        let above = runs.last_mut().filter(|run| {
            let last = run.area.last();
            run.reason == reason && last.col == at.col && last.row.index() + 1 == at.row.index()
        });
        match above {
            Some(run) => run.area = Area::new(run.area.first(), at),
            None => runs.push(ClosedCells {
                area: Area::new(at, at),
                reason,
            }),
        }
    }

    runs
}
