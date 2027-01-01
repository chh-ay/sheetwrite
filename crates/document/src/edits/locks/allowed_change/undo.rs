//! What locks and pivots say about taking a part of an edit back.

use sheetwrite_base::{Area, Cut, Shift};

use super::moves::{refused_cut, refused_pivots, refused_shift, refused_sort};
use super::settings::{refused_settings, refused_structure, refused_tabs};
use super::undone_objects::undone_objects;
use crate::area_index::AreaIndex;
use crate::change::edit_part::{EditPart, InPlaceChange, MovePart};
use crate::change::{on_sheet, CellChange, ChangeRefusal, MoveChange};
use crate::document::DocumentChanges;
use crate::edits::apply::Permissions;
use crate::edits::locks::closed_cells::{
    less_protected, refused_content, refused_formats, Asked, FormatWish,
};
use crate::edits::problems::RefusedCells;
use crate::edits::target::Target;
use crate::edits::workbook::{EditedSheet, UndoableWorkbook};
use crate::ids::{ObjectScope, SheetId};
use crate::object::change::ObjectKey;
use crate::problem::{Problem, ProblemCode};
use crate::sheet_area::SheetArea;
use crate::style_runs::StyleRuns;
use crate::undo_step::already_closed::{AlreadyClosed, Closer};

/// A part of an undo that nothing has closed since its edit. Whoever makes an undo takes
/// nothing else.
#[derive(Debug)]
pub struct AllowedUndo(EditPart);

/// What of a part can be made.
pub(in crate::edits) struct Undone {
    /// `None` when nothing is left. A move is made whole or not at all.
    pub(in crate::edits) allowed: Option<AllowedUndo>,
    pub(in crate::edits) left_out: Vec<SheetArea>,
    /// Why something is left out. Empty when all of it is allowed.
    pub(in crate::edits) problems: Vec<Problem>,
}

impl AllowedUndo {
    pub(in crate::edits) const fn part(&self) -> &EditPart {
        &self.0
    }

    #[must_use]
    pub fn into_part(self) -> EditPart {
        self.0
    }

    /// Without the cells that somebody has closed since the edit. The workbook has to be in
    /// the state in which the part is made.
    #[inline(never)]
    pub(in crate::edits) fn ask(
        part: EditPart,
        workbook: &impl UndoableWorkbook,
        asked: &Asked<'_>,
    ) -> Result<Undone, ChangeRefusal> {
        let stops = stops(&part, workbook, asked)?;
        let left = match part {
            whole if stops.is_empty() => Some(whole),
            EditPart::Move(_) => None,
            // A sheet can't come back or go in part.
            EditPart::InPlace(_) if !stops.settings.is_empty() => None,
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
        for Stop {
            sheet_id, cells, ..
        } in stops.cells
        {
            let areas = cells.areas.iter();
            let left_out = areas.map(|&area| on_sheet(&sheet_id, area));
            undone.left_out.extend(left_out);
            undone.problems.push(cells.problem);
        }
        let of_objects = stops.objects.into_iter().map(|own| own.cells.problem);
        undone.problems.extend(of_objects);
        let of_settings = stops.settings.into_iter().map(|(_, cells)| cells.problem);
        undone.problems.extend(of_settings);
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
        let of_cells = stops.cells.into_iter().map(|own| (own.sheet_id, own.cells));
        let objects = stops.objects.into_iter();
        let of_objects = objects.map(|own| (own.sheet_id, own.cells));
        for (sheet_id, cells) in of_cells.chain(of_objects).chain(stops.settings) {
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

/// What of a part can't be made.
#[derive(Default)]
struct Stops {
    cells: Vec<Stop>,
    objects: Vec<ClosedObject>,
    /// Of settings and tabs, with their sheet.
    settings: Vec<(SheetId, RefusedCells)>,
}

impl Stops {
    const fn is_empty(&self) -> bool {
        self.cells.is_empty() && self.objects.is_empty() && self.settings.is_empty()
    }
}

struct Stop {
    sheet_id: SheetId,
    writes: Writes,
    cells: RefusedCells,
}

/// It is left out whole.
struct ClosedObject {
    key: ObjectKey,
    sheet_id: SheetId,
    cells: RefusedCells,
}

/// Locks answer differently for a cell's content and for its format.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Writes {
    Content,
    Formats,
}

/// What a part writes on one sheet.
struct WrittenCells<'p> {
    sheet_id: &'p SheetId,
    writes: Writes,
    areas: Vec<Area>,
    /// Those that the cells get.
    styles: Vec<&'p StyleRuns>,
}

/// What stands beside a move belongs to it and asks nothing.
fn stops(
    part: &EditPart,
    workbook: &impl UndoableWorkbook,
    asked: &Asked<'_>,
) -> Result<Stops, ChangeRefusal> {
    let mut stops = Stops::default();
    let changes = match part {
        EditPart::Move(MovePart { moved, .. }) => {
            stops.cells = stops_of_move(moved, workbook, asked)?;
            return Ok(stops);
        }
        EditPart::InPlace(changes) => changes,
    };

    // Its tab says yes or no to all that is on a sheet that comes back or goes.
    let comes_or_goes = |sheet_id: &SheetId| {
        let mut documents = changes.iter().filter_map(InPlaceChange::as_objects);
        documents.any(|own| own.adds_sheet(sheet_id) || own.removes_sheet(sheet_id))
    };
    for written in written_cells(changes) {
        if !comes_or_goes(written.sheet_id) {
            let of_cells = stops_of_cells(&written, workbook, asked)?;
            stops.cells.extend(of_cells);
        }
    }
    for own in changes.iter().filter_map(InPlaceChange::as_objects) {
        let closed = closed_objects(own, &comes_or_goes, workbook, asked)?;
        stops.objects.extend(closed);
        let closed = closed_settings(own, &comes_or_goes, workbook, asked)?;
        stops.settings.extend(closed);
    }
    Ok(stops)
}

/// What the workbook itself has, such as its protection, closes nothing: whoever may open it
/// can change that.
fn closed_settings(
    changes: &DocumentChanges,
    comes_or_goes: &dyn Fn(&SheetId) -> bool,
    workbook: &impl UndoableWorkbook,
    asked: &Asked<'_>,
) -> Result<Vec<(SheetId, RefusedCells)>, ChangeRefusal> {
    let mut closed = Vec::new();
    for change in &changes.tabs {
        let sheet_id = change.sheet_id();
        let refused = if changes.adds_sheet(sheet_id) {
            refused_structure(workbook).into_iter().collect()
        } else {
            let sheet = sheet_with_id(sheet_id, workbook)?;
            refused_tabs(&sheet, std::slice::from_ref(change), workbook, asked)
        };
        closed.extend(refused.into_iter().map(|cells| (sheet_id.clone(), cells)));
    }

    let on_other_sheets = changes.settings.iter();
    for (sheet_id, change) in on_other_sheets.filter(|(own, _)| !comes_or_goes(own)) {
        let sheet = sheet_with_id(sheet_id, workbook)?;
        let refused = refused_settings(&sheet, change, workbook, asked).into_iter();
        closed.extend(refused.map(|cells| (sheet_id.clone(), cells)));
    }
    Ok(closed)
}

/// A paste between locked cells is thousands of changes, and every question reads the locks
/// again. So all cells of a sheet are one question.
fn written_cells(changes: &[InPlaceChange]) -> Vec<WrittenCells<'_>> {
    let mut written: Vec<WrittenCells<'_>> = Vec::new();
    for cells in changes.iter().filter_map(InPlaceChange::as_cells) {
        let Some(writes) = asked_writes(cells) else {
            continue;
        };

        let sheet_id = cells.sheet_id();
        let areas = cells.written_areas();
        let styles = if let CellChange::Styles { styles, .. } = cells {
            Some(styles)
        } else {
            None
        };
        let same = written
            .iter_mut()
            .find(|other| other.writes == writes && other.sheet_id == sheet_id);
        match same {
            Some(known) => {
                known.areas.extend(areas);
                known.styles.extend(styles);
            }
            None => written.push(WrittenCells {
                sheet_id,
                writes,
                areas,
                styles: styles.into_iter().collect(),
            }),
        }
    }
    written
}

/// `None` for a change that nobody has to be allowed to make.
const fn asked_writes(cells: &CellChange) -> Option<Writes> {
    match cells {
        // Nobody asked for the cells of a formula that only follows a move.
        CellChange::FollowedFormulas { .. } => None,
        CellChange::Styles { .. } => Some(Writes::Formats),
        CellChange::Block { .. }
        | CellChange::ScatteredCells { .. }
        | CellChange::ClearCells(_) => Some(Writes::Content),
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
        let mut stops = stops_on(source, Writes::Content, refused.at_source);
        stops.extend(stops_on(target, Writes::Content, refused.at_target));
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
                Writes::Content,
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
            Ok(stops_on(sort.sheet_id(), Writes::Content, refused))
        }
    }
}

fn stops_of_cells(
    written: &WrittenCells<'_>,
    workbook: &impl UndoableWorkbook,
    asked: &Asked<'_>,
) -> Result<Vec<Stop>, ChangeRefusal> {
    let WrittenCells {
        sheet_id,
        writes,
        areas,
        styles,
    } = written;
    let sheet = sheet_with_id(sheet_id, workbook)?;
    let refused = match writes {
        Writes::Formats => {
            let wish = FormatWish::KeepsLocks;
            let mut refused = refused_formats(&sheet, areas, workbook, asked, wish);
            refused.extend(less_protected(&sheet, styles, workbook, asked));
            refused
        }
        Writes::Content => {
            let mut refused = refused_pivots(&sheet, areas, workbook, asked);
            refused.extend(refused_content(&sheet, areas, workbook, asked));
            refused
        }
    };
    Ok(stops_on(sheet_id, *writes, refused))
}

fn closed_objects(
    objects: &DocumentChanges,
    comes_or_goes: &dyn Fn(&SheetId) -> bool,
    workbook: &impl UndoableWorkbook,
    asked: &Asked<'_>,
) -> Result<Vec<ClosedObject>, ChangeRefusal> {
    let mut closed = Vec::new();
    for undone in undone_objects(objects, comes_or_goes, workbook)? {
        let ObjectScope::Sheet(sheet_id) = &undone.key.scope else {
            continue;
        };
        let refused = undone.refused(workbook, asked).into_iter();
        closed.extend(refused.map(|cells| ClosedObject {
            key: undone.key.clone(),
            sheet_id: sheet_id.clone(),
            cells,
        }));
    }
    Ok(closed)
}

fn sheet_with_id(
    sheet_id: &SheetId,
    workbook: &impl UndoableWorkbook,
) -> Result<EditedSheet, ChangeRefusal> {
    let sheet = workbook.sheet_with_id(sheet_id);
    sheet.ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))
}

fn stops_on(
    sheet_id: &SheetId,
    writes: Writes,
    refused: impl IntoIterator<Item = RefusedCells>,
) -> Vec<Stop> {
    let stops = refused.into_iter().map(|cells| Stop {
        sheet_id: sheet_id.clone(),
        writes,
        cells,
    });
    stops.collect()
}

fn without(
    changes: Vec<InPlaceChange>,
    stops: &Stops,
) -> Result<Vec<InPlaceChange>, ChangeRefusal> {
    let closed_areas = ClosedAreas::of(&stops.cells);
    let open_objects = |mut objects: DocumentChanges| {
        for own in &stops.objects {
            objects.leave_out(&own.key, None);
        }
        (!objects.is_empty()).then_some(objects)
    };
    let mut left = Vec::with_capacity(changes.len());
    for change in changes {
        let cells = match change {
            InPlaceChange::Cells(cells) => cells,
            InPlaceChange::Objects(objects) => {
                left.extend(open_objects(objects).map(InPlaceChange::Objects));
                continue;
            }
            InPlaceChange::FollowedObjects(objects) => {
                left.extend(open_objects(objects).map(InPlaceChange::FollowedObjects));
                continue;
            }
        };
        let closed = closed_areas.under(&cells);
        if closed.is_empty() {
            left.push(cells.into());
            continue;
        }

        let rest = cells.without(&closed)?;
        left.extend(rest.changes.into_iter().map(InPlaceChange::from));
    }
    Ok(left)
}

/// The stopped areas of each sheet. An undo can have thousands of changes and as many of these.
struct ClosedAreas<'s>(Vec<(Writes, &'s SheetId, AreaIndex)>);

impl<'s> ClosedAreas<'s> {
    fn of(stops: &'s [Stop]) -> Self {
        let mut on_sheets: Vec<(Writes, &SheetId, Vec<Area>)> = Vec::new();
        for stop in stops {
            let same = on_sheets.iter_mut().find(|(writes, sheet_id, _)| {
                *writes == stop.writes && **sheet_id == stop.sheet_id
            });
            match same {
                Some((_, _, areas)) => areas.extend(&stop.cells.areas),
                None => on_sheets.push((stop.writes, &stop.sheet_id, stop.cells.areas.clone())),
            }
        }
        let indexed = on_sheets.into_iter();
        Self(
            indexed
                .map(|(writes, sheet_id, areas)| (writes, sheet_id, areas.into_iter().collect()))
                .collect(),
        )
    }

    /// The ones that this change writes into.
    fn under(&self, cells: &CellChange) -> Vec<Area> {
        let writes = asked_writes(cells);
        let own_areas = cells.written_areas();
        let on_sheet = self
            .0
            .iter()
            .filter(|(own, sheet_id, _)| Some(*own) == writes && *sheet_id == cells.sheet_id());
        on_sheet
            .flat_map(|(_, _, closed)| own_areas.iter().flat_map(|&area| closed.meeting(area)))
            .collect()
    }
}
