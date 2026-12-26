//! What locks and pivots say about taking a part of an edit back.

use sheetwrite_base::place::Area;
use sheetwrite_base::shift::Cut;
use sheetwrite_base::shift::Shift;

use super::moves::{refused_cut, refused_pivots, refused_shift, refused_sort};
use crate::address::sheet_area::SheetArea;
use crate::document::ids::SheetId;
use crate::document::object_type::ObjectType;
use crate::document::DocumentChanges;
use crate::edit::change::edit_part::EditPart;
use crate::edit::change::edit_part::InPlaceChange;
use crate::edit::change::edit_part::MovePart;
use crate::edit::change::on_sheet;
use crate::edit::change::CellChange;
use crate::edit::change::ChangeRefusal;
use crate::edit::change::MoveChange;
use crate::edit::edits::apply::Permissions;
use crate::edit::edits::closed_cells::refused_content;
use crate::edit::edits::closed_cells::refused_formats;
use crate::edit::edits::closed_cells::Asked;
use crate::edit::edits::problems::RefusedCells;
use crate::edit::edits::target::Target;
use crate::edit::edits::workbook::EditedSheet;
use crate::edit::edits::workbook::UndoableWorkbook;
use crate::edit::undo_step::already_closed::AlreadyClosed;
use crate::edit::undo_step::already_closed::Closer;
use crate::problem::{Problem, ProblemCode};

/// A part of an undo that nothing has closed since its edit. Whoever makes an undo takes
/// nothing else.
#[derive(Debug)]
pub struct AllowedUndo(EditPart);

/// What of a part can be made.
pub(in crate::edit::edits) struct Undone {
    /// `None` when nothing is left. A move is made whole or not at all.
    pub(in crate::edit::edits) allowed: Option<AllowedUndo>,
    pub(in crate::edit::edits) left_out: Vec<SheetArea>,
    /// Why something is left out. Empty when all of it is allowed.
    pub(in crate::edit::edits) problems: Vec<Problem>,
}

impl AllowedUndo {
    pub(in crate::edit::edits) const fn part(&self) -> &EditPart {
        &self.0
    }

    #[must_use]
    pub fn into_part(self) -> EditPart {
        self.0
    }

    /// Without the cells that somebody has closed since the edit. The workbook has to be in
    /// the state in which the part is made.
    pub(in crate::edit::edits) fn ask(
        part: EditPart,
        workbook: &impl UndoableWorkbook,
        asked: &Asked<'_>,
    ) -> Result<Undone, ChangeRefusal> {
        let stops = stops(&part, workbook, asked)?;
        let is_stopped = stops.iter().any(|of_change| !of_change.is_empty());
        let left = match part {
            whole if !is_stopped => Some(whole),
            EditPart::Move(_) => None,
            EditPart::InPlace(changes) => {
                let left = without(changes, &stops)?;
                (!left.is_empty()).then_some(EditPart::InPlace(left))
            }
        };

        let mut undone = Undone {
            allowed: left.map(Self),
            left_out: Vec::new(),
            problems: Vec::new(),
        };
        for Stop { sheet_id, cells } in stops.into_iter().flatten() {
            let areas = cells.areas.iter();
            let left_out = areas.map(|&area| on_sheet(&sheet_id, area));
            undone.left_out.extend(left_out);
            undone.problems.push(cells.problem);
        }
        Ok(undone)
    }
}

impl AlreadyClosed {
    /// Asked right after a part of an edit was made, about what takes that part back.
    #[must_use]
    pub fn right_after(way_back: &EditPart, workbook: &impl UndoableWorkbook) -> Self {
        let mut closed = Self::default();
        // What refuses the undo by itself, such as a missing sheet, needs no answer.
        let Ok(stops) = stops(
            way_back,
            workbook,
            &Asked::for_edit(&Permissions::default()),
        ) else {
            return closed;
        };
        for Stop { sheet_id, cells } in stops.into_iter().flatten() {
            // Nobody knows yet what a cell says that isn't loaded, and what would leave the
            // sheet is lost whenever it was written.
            let is_known =
                cells.problem.code != ProblemCode::NotLoaded && cells.closer != Closer::EndOfSheet;
            if is_known {
                closed.add(&cells.closer, &sheet_id, &cells.areas);
            }
        }
        closed
    }
}

struct Stop {
    sheet_id: SheetId,
    cells: RefusedCells,
}

/// One list for each change of the part. A move has only one: what stands beside it belongs to
/// it and asks nothing.
type StopsOfPart = Vec<Vec<Stop>>;

fn stops(
    part: &EditPart,
    workbook: &impl UndoableWorkbook,
    asked: &Asked<'_>,
) -> Result<StopsOfPart, ChangeRefusal> {
    match part {
        EditPart::Move(MovePart { moved, .. }) => Ok(vec![stops_of_move(moved, workbook, asked)?]),
        EditPart::InPlace(changes) => {
            let of_changes = changes.iter().map(|change| match change {
                InPlaceChange::Cells(cells) => stops_of_cells(cells, workbook, asked),
                InPlaceChange::Objects(objects) => {
                    check_objects(objects)?;
                    Ok(Vec::new())
                }
            });
            of_changes.collect()
        }
    }
}

fn stops_of_move(
    moved: &MoveChange,
    workbook: &impl UndoableWorkbook,
    asked: &Asked<'_>,
) -> Result<Vec<Stop>, ChangeRefusal> {
    let of_cut = |source: &SheetId, target: &SheetId, cut: Cut| {
        let from = sheet_with_id(source, workbook)?;
        let to = sheet_with_id(target, workbook)?;
        let source_cells = Target {
            sheet: &from,
            area: cut.source(),
        };
        let target_cells = Target {
            sheet: &to,
            area: cut.target(),
        };
        let refused = refused_cut(&source_cells, &target_cells, workbook, asked);
        let mut stops = stops_on(source, refused.at_source);
        stops.extend(stops_on(target, refused.at_target));
        Ok(stops)
    };

    match moved {
        MoveChange::Shift {
            sheet,
            shift: Shift::Cut(cut),
        } => of_cut(sheet, sheet, *cut),
        MoveChange::CutToSheet {
            source,
            target,
            cut,
        } => of_cut(source, target, *cut),
        MoveChange::Shift {
            sheet: sheet_id,
            shift: shift @ (Shift::Lines(_) | Shift::Part(_)),
        } => {
            let sheet = sheet_with_id(sheet_id, workbook)?;
            Ok(stops_on(
                sheet_id,
                refused_shift(&sheet, *shift, workbook, asked),
            ))
        }
        MoveChange::Permute(sort) => {
            let sheet = sheet_with_id(sort.sheet_id(), workbook)?;
            let areas = sort.areas().into_iter();
            let refused = areas.flat_map(|area| {
                let sorted = Target {
                    sheet: &sheet,
                    area,
                };
                refused_sort(&sorted, workbook, asked)
            });
            Ok(stops_on(sort.sheet_id(), refused))
        }
    }
}

fn stops_of_cells(
    cells: &CellChange,
    workbook: &impl UndoableWorkbook,
    asked: &Asked<'_>,
) -> Result<Vec<Stop>, ChangeRefusal> {
    let is_format = match cells {
        // Nobody asked for the cells of a formula that only follows a move.
        CellChange::FollowedFormulas { .. } => return Ok(Vec::new()),
        CellChange::Styles { .. } => true,
        CellChange::Block { .. }
        | CellChange::ScatteredCells { .. }
        | CellChange::ClearCells(_) => false,
    };

    let sheet = sheet_with_id(cells.sheet_id(), workbook)?;
    let refused = cells.written_areas().into_iter().flat_map(|area| {
        let target = Target {
            sheet: &sheet,
            area,
        };
        if is_format {
            return refused_formats(&target, workbook, asked, false);
        }
        let mut refused = refused_pivots(&target, workbook, asked);
        refused.extend(refused_content(&target, workbook, asked));
        refused
    });
    Ok(stops_on(cells.sheet_id(), refused))
}

/// Objects that change without a move beside them. A new kind of object has to say here what
/// its undo asks.
fn check_objects(changes: &DocumentChanges) -> Result<(), ChangeRefusal> {
    if !changes.tabs.is_empty() || !changes.settings.is_empty() {
        return Err(ChangeRefusal::NotMadeHere);
    }

    let mut kinds = changes.objects.iter().map(|(key, _)| key.object_type);
    let is_known = kinds.all(|kind| match kind {
        // The marks of spills say what the sheet shows already, and a table remembers the keys
        // of a sort that moved no row.
        ObjectType::SpillHolder | ObjectType::Table => true,
        ObjectType::Note
        | ObjectType::Link
        | ObjectType::Merge
        | ObjectType::ProtectedRange
        | ObjectType::ValidationRule
        | ObjectType::ConditionalFormat
        | ObjectType::DefinedName
        | ObjectType::NamedView
        | ObjectType::Picture
        | ObjectType::SparklineGroup
        | ObjectType::Chart
        | ObjectType::Slicer
        | ObjectType::Timeline
        | ObjectType::DashboardItem
        | ObjectType::Relationship
        | ObjectType::Measure
        | ObjectType::CalculatedColumn
        | ObjectType::DateTable
        | ObjectType::Hierarchy
        | ObjectType::StoredTable
        | ObjectType::SavedQuery
        | ObjectType::Pivot => false,
    });
    if is_known {
        Ok(())
    } else {
        Err(ChangeRefusal::NotMadeHere)
    }
}

fn sheet_with_id(
    sheet_id: &SheetId,
    workbook: &impl UndoableWorkbook,
) -> Result<EditedSheet, ChangeRefusal> {
    let sheet = workbook.sheet_with_id(sheet_id);
    sheet.ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))
}

fn stops_on(sheet_id: &SheetId, refused: impl IntoIterator<Item = RefusedCells>) -> Vec<Stop> {
    let stops = refused.into_iter().map(|cells| Stop {
        sheet_id: sheet_id.clone(),
        cells,
    });
    stops.collect()
}

/// `stops` has one entry for each change.
fn without(
    changes: Vec<InPlaceChange>,
    stops: &[Vec<Stop>],
) -> Result<Vec<InPlaceChange>, ChangeRefusal> {
    let mut left = Vec::with_capacity(changes.len());
    for (change, of_change) in changes.into_iter().zip(stops) {
        let InPlaceChange::Cells(cells) = &change else {
            left.push(change);
            continue;
        };
        if of_change.is_empty() {
            left.push(change);
            continue;
        }

        let areas = of_change.iter().flat_map(|stop| stop.cells.areas.iter());
        let closed: Vec<Area> = areas.copied().collect();
        let rest = cells.without(&closed)?;
        left.extend(rest.changes.into_iter().map(InPlaceChange::from));
    }
    Ok(left)
}
