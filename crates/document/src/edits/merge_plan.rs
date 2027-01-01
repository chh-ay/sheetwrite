//! Merging cells, with the result that Excel gives.

use sheetwrite_base::{Area, CellPos};

use crate::address::A1Reference;
use crate::edits::edit::EditAction;
use crate::edits::locks::allowed_change::{AskedCells, EditedObject, WritableCells};
use crate::edits::object_plan::ObjectPlace;
use crate::edits::plan::{allowed, check_no_cell_twice, no_answer, without_unused_lines, Planner};
use crate::edits::target::{sheet_of, Refusal, Target};
use crate::edits::workbook::EditedSheet;
use crate::ids::SheetId;
use crate::merge::{Merge, MergeArea};
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::for_each_area;
use crate::problem::{Problem, ProblemCode};

impl Planner<'_> {
    pub(super) fn merge_cells(&mut self, address: &A1Reference) -> Result<(), Refusal> {
        let sheet = sheet_of(self.workbook, address)?;
        check_no_cell_twice(address)?;

        // Two areas can grow from the same merge. Then they become one.
        let mut grown: Vec<GrownArea> = Vec::new();
        for &named in address.areas() {
            if !sheet.whole.covers(named) {
                let message = format!("{address} reaches past the end of the sheet.");
                let problem = Problem::new(ProblemCode::OutsideSheet, message);
                return Err(Box::new(problem.at(address.clone())));
            }

            let mut merges = self.merges_grown_from(&sheet.sheet_id, named);
            while let Some(met) = grown
                .iter()
                .position(|other| other.area.intersects(merges.area))
            {
                let joined = merges.area.around(grown.remove(met).area);
                merges = self.merges_grown_from(&sheet.sheet_id, joined);
            }
            grown.push(merges);
        }

        let mut planned = Vec::with_capacity(grown.len());
        for merges in grown {
            let is_merged = |merge: &Merge| merge.area.area() == merges.area;
            match MergeArea::new(merges.area) {
                Some(merged) if !merges.inside.iter().any(is_merged) => {
                    planned.extend(self.ask_for_merge(&sheet, merged, merges.inside)?);
                }
                _ => {
                    let message = format!("There is nothing to merge in {address}.");
                    self.report(Problem::new(ProblemCode::NoChange, message).at(address.clone()));
                }
            }
        }

        // Everything is decided on the cells as they are, so the objects on them go first.
        let place = ObjectPlace::on_sheet(sheet.clone());
        for merge in &planned {
            self.remove_notes_and_merges(&sheet, &place, merge);
        }
        self.take_covered_cells(&planned)?;
        for merge in planned {
            self.merge(&sheet, &place, &merge)?;
        }
        Ok(())
    }

    /// A merge that sticks out of the area makes it larger, and can then meet others.
    fn merges_grown_from(&self, sheet_id: &SheetId, named: Area) -> GrownArea {
        let mut area = named;
        let mut inside: Vec<Merge> = Vec::new();
        // Only the added cells are asked: many merges in a staircase make it larger one by one.
        let mut asked: Option<Area> = None;
        let mut added = vec![named];
        while !added.is_empty() {
            let known = inside.len();
            let on_added = self
                .workbook
                .objects_on(sheet_id, ObjectType::Merge, &added);
            let is_new = |own: &Merge| asked.is_none_or(|all| !own.area.area().intersects(all));
            inside.extend(on_added.into_iter().filter_map(merge).filter(is_new));

            let grown = inside[known..]
                .iter()
                .fold(area, |all, own| all.around(own.area.area()));
            added = grown.without(area);
            asked = Some(area);
            area = grown;
        }

        GrownArea { area, inside }
    }

    /// `None` when its cells can't all be merged. The refusal is reported then.
    fn ask_for_merge(
        &mut self,
        sheet: &EditedSheet,
        merged: MergeArea,
        inside: Vec<Merge>,
    ) -> Result<Option<PlannedMerge>, Refusal> {
        let area = merged.area();
        let target = Target { sheet, area };
        self.check_size(&target)?;

        let mut open = self.ask_locks(&target).open();
        open.retain(|cells| cells.area() == area);
        let Some(cells) = self.writable(&target, open)?.pop() else {
            return Ok(None);
        };
        self.check_loaded(&target, cells.open().cells())?;

        let corner = merged.first();
        // Recorded in Excel: a note in the corner counts as content, so nothing moves there.
        let at_corner = Area::new(corner, corner);
        let corner_notes =
            self.workbook
                .objects_on(&sheet.sheet_id, ObjectType::Note, &[at_corner]);
        let first_content = self.workbook.first_content(cells.open().cells());
        let kept = if corner_notes.is_empty() {
            first_content.unwrap_or(corner)
        } else {
            corner
        };

        let covered = area.without_all(&[corner, kept].map(|at| Area::new(at, at)));
        let reference = target.reference(area);
        let parts = covered.iter().map(|&own| cells.part(own));
        let covered_cells = allowed(parts.collect(), &reference)?;
        Ok(Some(PlannedMerge {
            merged,
            inside,
            cells,
            kept,
            covered,
            covered_cells,
        }))
    }

    fn remove_notes_and_merges(
        &mut self,
        sheet: &EditedSheet,
        place: &ObjectPlace,
        merge: &PlannedMerge,
    ) {
        for old in &merge.inside {
            let removed = EditedObject::Removed(DocumentObject::Merge(old.clone()));
            self.keep_object(place, removed);
        }
        // A note never moves along.
        let corner = merge.merged.first();
        let others = merge.merged.area().without(Area::new(corner, corner));
        self.remove_notes(sheet, place, &others);
    }

    fn take_covered_cells(&mut self, planned: &[PlannedMerge]) -> Result<(), Refusal> {
        let covered: Vec<_> = planned
            .iter()
            .flat_map(|merge| &merge.covered_cells)
            .map(|part| AskedCells::Content(part.open()))
            .collect();
        for object_type in [ObjectType::ValidationRule, ObjectType::ConditionalFormat] {
            self.take_cells(&covered, object_type, |_, _| true)?;
        }

        let whole: Vec<_> = planned
            .iter()
            .map(|merge| AskedCells::Content(merge.cells.open()))
            .collect();
        // One that is on other cells of the merge too leaves the corner as well.
        self.take_cells(&whole, ObjectType::Link, |link, cells| {
            let mut merges = planned
                .iter()
                .filter(|merge| merge.merged.area() == cells.area);
            merges.any(|merge| merge.covers_part_of(link))
        })?;
        Ok(())
    }

    /// Empties the covered cells, and then moves the content that stays to the corner.
    fn merge(
        &mut self,
        sheet: &EditedSheet,
        place: &ObjectPlace,
        merge: &PlannedMerge,
    ) -> Result<(), Refusal> {
        let PlannedMerge {
            merged,
            cells,
            kept,
            ..
        } = merge;
        let (area, corner) = (merged.area(), merged.first());
        let target = Target { sheet, area };
        let reference = target.reference(area);
        let staying = [corner, *kept].map(|at| Area::new(at, at));

        // Objects can be on cells of a whole row that the sheet doesn't store, but no content.
        let stored = without_unused_lines(area, sheet.stored);
        let mut is_written = false;
        for own in stored.without_all(&staying) {
            let part = allowed(cells.part(own), &reference)?;
            let styles = self
                .workbook
                .styles_after(part.open().cells(), None)
                .map_err(|reason| no_answer(EditAction::MergeCells, reason))?;
            if !styles.changes_nothing() {
                let plain = allowed(part.restyle_along(styles), &reference)?;
                self.list.changes.push(plain);
                is_written = true;
            }
            if self.workbook.first_content(part.open().cells()).is_some() {
                self.list.changes.push(part.clear());
                is_written = true;
            }
        }

        if *kept != corner {
            let moved = allowed(cells.move_cell(*kept, corner), &reference)?;
            self.list.changes.push(moved);
            is_written = true;
        }
        if is_written {
            self.list.written_cells.push(reference);
        }

        let id = self.workbook.new_object_id();
        let new = Merge { id, area: *merged };
        self.keep_object(place, EditedObject::New(DocumentObject::Merge(new)));
        Ok(())
    }

    /// Returns whether there was one.
    pub(super) fn remove_notes(
        &mut self,
        sheet: &EditedSheet,
        place: &ObjectPlace,
        cells: &[Area],
    ) -> bool {
        let notes = self
            .workbook
            .objects_on(&sheet.sheet_id, ObjectType::Note, cells);
        let has_notes = !notes.is_empty();
        for note in notes {
            self.keep_object(place, EditedObject::Removed(note));
        }

        has_notes
    }
}

/// A merge whose cells are open.
struct PlannedMerge {
    merged: MergeArea,
    /// The merges that it takes the place of.
    inside: Vec<Merge>,
    cells: WritableCells,
    /// The cell whose content goes to the corner.
    kept: CellPos,
    /// All cells but the corner and the kept one.
    covered: Vec<Area>,
    covered_cells: Vec<WritableCells>,
}

impl PlannedMerge {
    fn covers_part_of(&self, object: &DocumentObject) -> bool {
        let mut is_covered = false;
        for_each_area(object, &mut |own| {
            is_covered |= self.covered.iter().any(|area| area.intersects(own));
        });
        is_covered
    }
}

/// An area that no merge sticks out of, with the merges in it.
struct GrownArea {
    area: Area,
    inside: Vec<Merge>,
}

pub(super) fn merge(object: DocumentObject) -> Option<Merge> {
    if let DocumentObject::Merge(own) = object {
        Some(own)
    } else {
        None
    }
}
