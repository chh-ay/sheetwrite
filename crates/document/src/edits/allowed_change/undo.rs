//! What locks and pivots say about taking an edit back.

use sheetwrite_base::{Area, LineShift, Shift};

use super::moves::{cut_problems, shift_problems, sort_problems};
use super::AllowedChange;
use crate::block_area::{area_of_block, cells_of_lines};
use crate::cell_block::{BlockCell, CellOffset};
use crate::change::after_earlier_lines::AfterEarlier;
use crate::change::{on_sheet, Change, ChangeRefusal, NoRoom, WrittenCells};
use crate::document::DocumentChanges;
use crate::edits::apply::Permissions;
use crate::edits::closed_cells::{refused_content, refused_formats};
use crate::edits::open_cells::open_cells;
use crate::edits::problems::{fixed_problem, RefusedCells};
use crate::edits::target::Target;
use crate::edits::workbook::{CalculatedCells, EditedSheet, EditedWorkbook, UndoableWorkbook};
use crate::ids::SheetId;
use crate::moved_cells::MadeBy;
use crate::object::change::ObjectKey;
use crate::object_type::ObjectType;
use crate::problem::Problem;
use crate::sheet_area::SheetArea;

/// What an undo may write, and what stays as it is.
pub(in crate::edits) struct UndoneCells {
    pub(in crate::edits) allowed: Vec<AllowedChange>,
    pub(in crate::edits) left_out: Vec<SheetArea>,
    /// Why, for the cells that are left out.
    pub(in crate::edits) problems: Vec<Problem>,
}

/// Why no part of a step is made.
pub(in crate::edits) enum NotUndone {
    Refused(ChangeRefusal),
    Closed(Vec<Problem>),
}

impl From<ChangeRefusal> for NotUndone {
    fn from(refusal: ChangeRefusal) -> Self {
        Self::Refused(refusal)
    }
}

/// One entry for each change.
type AreasOfChanges = Vec<Vec<Area>>;

/// The cells of a change that are closed to the caller.
#[derive(Default)]
struct ClosedOfChange {
    locked: Vec<Area>,
    /// No undo opens these. The value would only stop the pivot.
    filled_by_pivots: Vec<Area>,
    problems: Vec<Problem>,
}

impl ClosedOfChange {
    fn all(&self) -> Vec<Area> {
        [self.locked.as_slice(), &self.filled_by_pivots].concat()
    }
}

impl AllowedChange {
    const fn undone(change: Change) -> Self {
        Self {
            change,
            made_by: MadeBy::Undo,
        }
    }

    /// A move back asks what the move asked. It comes first in `part`; the rest brings back
    /// what the move took away, so nothing else is asked.
    pub(in crate::edits) fn undo_move(
        part: &[Change],
        workbook: &mut impl UndoableWorkbook,
        given: &Permissions,
    ) -> Result<Vec<Self>, NotUndone> {
        let mut problems = Vec::new();
        for change in part {
            let closed = move_problems(change, workbook, given)?;
            // As for cells: what the sort itself has closed may be opened again, such as a row
            // that is locked in its new place, or an array that fills only there.
            let is_opened = !closed.is_empty()
                && matches!(change, Change::Permute(_))
                && workbook
                    .on_trial(std::slice::from_ref(change), |tried| {
                        move_problems(change, tried, given)
                    })??
                    .is_empty();
            if !is_opened {
                problems.extend(closed);
            }
        }

        if problems.is_empty() {
            Ok(part.iter().cloned().map(Self::undone).collect())
        } else {
            Err(NotUndone::Closed(problems))
        }
    }

    /// Leaves out cells that are closed before and after the undo, and nothing else: an
    /// undo that opens a row may write to it.
    pub(in crate::edits) fn undo_cells(
        changes: &[Change],
        workbook: &mut impl UndoableWorkbook,
        given: &Permissions,
    ) -> Result<UndoneCells, ChangeRefusal> {
        let mut before = closed_in(changes, workbook, given)?;
        for (closed, change) in before.iter_mut().zip(changes) {
            // The blank cells of an inserted row, for example, which are written once more.
            if is_there_already(change, workbook) {
                *closed = ClosedOfChange::default();
            }
        }
        let left_out = stays_closed(changes, &before, workbook, given)?;
        let allowed = without(changes, &left_out)?;

        let with_left_out = before
            .into_iter()
            .zip(&left_out)
            .filter(|(_, areas)| !areas.is_empty());
        let problems = with_left_out.flat_map(|(one, _)| one.problems).collect();
        let sheets = changes.iter().map(Change::written_cells);
        let areas = sheets.zip(&left_out).flat_map(|(written, areas)| {
            let sheet_id = written.map(|cells| cells.sheet_id);
            areas.iter().filter_map(move |&area| {
                Some(SheetArea {
                    sheet_id: sheet_id?.clone(),
                    area,
                })
            })
        });

        Ok(UndoneCells {
            allowed: allowed.into_iter().map(Self::undone).collect(),
            left_out: areas.collect(),
            problems,
        })
    }
}

fn sheet_with_id(
    workbook: &impl UndoableWorkbook,
    sheet_id: &SheetId,
) -> Result<EditedSheet, ChangeRefusal> {
    let sheet = workbook.sheet_with_id(sheet_id);
    sheet.ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))
}

/// None for what isn't a move.
fn move_problems(
    change: &Change,
    workbook: &impl UndoableWorkbook,
    given: &Permissions,
) -> Result<Vec<Problem>, ChangeRefusal> {
    Ok(match change {
        Change::Shift { sheet, shift } => {
            let on_sheet = sheet_with_id(workbook, sheet)?;
            shift_problems(&on_sheet, *shift, MadeBy::Undo, workbook, given)
        }
        Change::CutToSheet {
            source,
            target,
            cut,
        } => {
            let from = sheet_with_id(workbook, source)?;
            let to = sheet_with_id(workbook, target)?;
            cut_problems(&from, &to, *cut, workbook, given)
        }
        Change::Permute(sort) => {
            let sheet = sheet_with_id(workbook, sort.sheet_id())?;
            let areas = sort.areas().into_iter();
            let problems = areas.flat_map(|area| {
                let target = Target {
                    sheet: &sheet,
                    area,
                };
                sort_problems(&target, workbook, given)
            });
            problems.collect()
        }

        Change::Cells { .. }
        | Change::ScatteredCells { .. }
        | Change::ClearCells(_)
        | Change::Styles { .. }
        | Change::Document(_) => Vec::new(),
    })
}

/// For each change, its cells that are closed now and once the undo is made.
fn stays_closed(
    changes: &[Change],
    before: &[ClosedOfChange],
    workbook: &mut impl UndoableWorkbook,
    given: &Permissions,
) -> Result<AreasOfChanges, ChangeRefusal> {
    if before.iter().all(|one| one.all().is_empty()) {
        return Ok(vec![Vec::new(); changes.len()]);
    }

    let after = after_making(changes, changes, workbook, given)?;
    let left_out = closed_both_times(changes, before, &after);
    if left_out.iter().all(Vec::is_empty) {
        return Ok(left_out);
    }

    // A lock can depend on a cell that is left out, so what the first trial opened can stay
    // closed.
    let left = without(changes, &left_out)?;
    let after_that = after_making(&left, changes, workbook, given)?;
    if closed_both_times(changes, before, &after_that) == left_out {
        return Ok(left_out);
    }
    Ok(before.iter().map(ClosedOfChange::all).collect())
}

/// What is closed in the cells of `asked` once `made` are made. They are taken back.
fn after_making(
    made: &[Change],
    asked: &[Change],
    workbook: &mut impl UndoableWorkbook,
    given: &Permissions,
) -> Result<Vec<ClosedOfChange>, ChangeRefusal> {
    workbook.on_trial(made, |tried| closed_in(asked, tried, given))?
}

/// One entry for each change.
fn closed_in(
    changes: &[Change],
    workbook: &impl UndoableWorkbook,
    given: &Permissions,
) -> Result<Vec<ClosedOfChange>, ChangeRefusal> {
    let closed = changes
        .iter()
        .map(|change| closed_of(change, workbook, given));
    closed.collect()
}

fn closed_of(
    change: &Change,
    workbook: &impl UndoableWorkbook,
    given: &Permissions,
) -> Result<ClosedOfChange, ChangeRefusal> {
    let mut found = ClosedOfChange::default();
    let Some(WrittenCells { sheet_id, areas }) = asked_cells(change, workbook) else {
        return Ok(found);
    };

    let sheet = sheet_with_id(workbook, sheet_id)?;
    let is_format = matches!(change, Change::Styles { .. });
    for area in areas {
        let target = Target {
            sheet: &sheet,
            area,
        };
        let locked = if is_format {
            refused_formats(&target, workbook, given, false)
        } else {
            for RefusedCells { problem, areas } in filled_by_pivots(&target, workbook) {
                found.filled_by_pivots.extend(areas);
                found.problems.push(problem);
            }
            refused_content(&target, workbook, given)
        };
        for RefusedCells { problem, areas } in locked {
            found.locked.extend(areas);
            found.problems.push(problem);
        }
    }

    Ok(found)
}

fn is_there_already(change: &Change, workbook: &impl UndoableWorkbook) -> bool {
    let Change::Cells {
        sheet,
        first,
        block,
    } = change
    else {
        return false;
    };
    area_of_block(*first, block.size())
        .is_some_and(|area| workbook.holds(&on_sheet(sheet, area), block))
}

fn filled_by_pivots(target: &Target<'_>, workbook: &dyn EditedWorkbook) -> Vec<RefusedCells> {
    let pivots = workbook.pivots(&target.sheet.sheet_id).into_iter();
    let refused = pivots.filter_map(|area| {
        let filled = area.intersection(target.area)?;
        Some(RefusedCells {
            problem: fixed_problem(CalculatedCells::Pivot { id: None, area }, target.sheet),
            areas: vec![filled],
        })
    });
    refused.collect()
}

/// Not a formula that gets another text because its references moved: the edit didn't ask
/// for those cells either.
fn asked_cells<'c>(
    change: &'c Change,
    workbook: &impl UndoableWorkbook,
) -> Option<WrittenCells<'c>> {
    let mut written = change.written_cells()?;
    if let Change::ScatteredCells {
        sheet: sheet_id,
        cells,
    } = change
    {
        let content = cells.block().content();
        let places = (0..).zip(cells.places());
        let asked = places.filter(|&(row, &at)| {
            let offset = CellOffset { row, column: 0 };
            let after = content.and_then(|own| own.cell(offset));
            !matches!(after, Some(BlockCell::Formula(_))) || !workbook.has_formula(sheet_id, at)
        });
        written.areas = asked.map(|(_, &at)| Area::new(at, at)).collect();
    }

    Some(written)
}

/// The marks of spills only repeat what the sheet shows, so nothing is undone with them alone.
pub(in crate::edits) fn has_only_marks(change: &Change) -> bool {
    let Change::Document(own) = change else {
        return false;
    };
    let DocumentChanges {
        tabs,
        settings,
        objects,
        patches,
    } = own;
    let mut objects = objects.iter().map(|(key, _)| key.object_type);
    let mut patched = patches.iter().map(|patch| patch.whole().object_type());

    tabs.is_empty()
        && settings.is_empty()
        && objects.all(|kind| kind == ObjectType::SpillHolder)
        && patched.all(|kind| kind == ObjectType::SpillHolder)
}

/// Objects that nothing says yet what an undo has to ask for. Beside a move they belong to
/// it. Alone, a step has the marks of spills, which say what the sheet shows already, and
/// the keys that a table remembers of a sort.
pub(in crate::edits) fn has_unknown_objects(changes: &[Change]) -> bool {
    !changes.iter().any(Change::moves_cells)
        && changes.iter().any(|change| {
            let Change::Document(own) = change else {
                return false;
            };
            let is_known = |key: &ObjectKey| {
                matches!(key.object_type, ObjectType::SpillHolder | ObjectType::Table)
            };
            !own.tabs.is_empty()
                || !own.settings.is_empty()
                || !own.objects.iter().all(|(key, _)| is_known(key))
        })
}

/// For each change, the cells that both lists close.
fn closed_both_times(
    changes: &[Change],
    before: &[ClosedOfChange],
    after: &[ClosedOfChange],
) -> AreasOfChanges {
    let areas = changes.iter().map(Change::written_cells);

    areas
        .zip(before.iter().zip(after))
        .map(|(written, (one, other))| {
            let areas = written
                .map_or_else(Vec::new, |cells| cells.areas)
                .into_iter();
            areas
                .flat_map(|area| {
                    let mut open = open_cells(area, &one.locked);
                    open.extend(open_cells(area, &other.locked));
                    let filled = one.filled_by_pivots.iter();
                    let mut closed = open_cells(area, &open);
                    closed.extend(filled.filter_map(|cells| cells.intersection(area)));
                    closed
                })
                .collect()
        })
        .collect()
}

/// `left_out` has one entry for each change.
fn without(changes: &[Change], left_out: &[Vec<Area>]) -> Result<Vec<Change>, ChangeRefusal> {
    let mut left = Vec::with_capacity(changes.len());
    for (change, areas) in changes.iter().zip(left_out) {
        if areas.is_empty() {
            left.push(change.clone());
            continue;
        }

        match change.without(areas) {
            Ok(AfterEarlier::Left { changes, .. }) => left.extend(changes),
            Ok(AfterEarlier::NoLongerFits) => {}
            Err(_) => return Err(ChangeRefusal::NoRoom(NoRoom::Memory)),
        }
    }

    Ok(left)
}

/// How many changes are judged together: a move with what belongs to it, or cells up to the
/// next move.
pub(in crate::edits) fn count_of_first_part(changes: &[Change]) -> usize {
    match changes.first() {
        Some(moved) if moved.moves_cells() => {
            let behind = changes.iter().skip(1);
            1 + behind.take_while(|next| comes_with(moved, next)).count()
        }
        _ => changes.iter().take_while(|one| !one.moves_cells()).count(),
    }
}

/// Whether `next` brings back what `moved` took away: objects, or cells where the move makes
/// room. A sort takes nothing away.
fn comes_with(moved: &Change, next: &Change) -> bool {
    match next {
        Change::Document(_) => true,
        Change::Cells { .. } | Change::ClearCells(_) | Change::Styles { .. } => {
            if matches!(moved, Change::Permute(_)) {
                return false;
            }
            let mut room = moved.moved_areas();
            room.extend(inserted_cells(moved));

            let written = next.touched_areas();
            written.iter().all(|cells| {
                let mut own = room.iter().filter(|area| area.sheet_id == cells.sheet_id);
                own.any(|area| area.area.covers(cells.area))
            })
        }
        Change::ScatteredCells { .. }
        | Change::Shift { .. }
        | Change::CutToSheet { .. }
        | Change::Permute(_) => false,
    }
}

fn inserted_cells(moved: &Change) -> Option<SheetArea> {
    let Change::Shift {
        sheet,
        shift: Shift::Lines(LineShift::Insert(lines)),
    } = moved
    else {
        return None;
    };
    Some(on_sheet(sheet, cells_of_lines(*lines)?))
}
