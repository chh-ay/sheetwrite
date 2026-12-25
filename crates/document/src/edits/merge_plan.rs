//! Merging cells, with the result that Excel gives.

use sheetwrite_base::Area;

use crate::address::A1Reference;
use crate::areas::Areas;
use crate::edits::allowed_change::{EditedObject, RestylableCells, WritableCells};
use crate::edits::edit::EditAction;
use crate::edits::object_plan::ObjectPlace;
use crate::edits::plan::{allowed, not_possible, Planner};
use crate::edits::target::{sheet_of, Refusal, Target};
use crate::edits::workbook::EditedSheet;
use crate::ids::SheetId;
use crate::link::Link;
use crate::merge::{Merge, MergeArea};
use crate::object::patch::ObjectPatch;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::problem::{Problem, ProblemCode};

impl Planner<'_> {
    pub(super) fn merge_cells(&mut self, address: &A1Reference) -> Result<(), Refusal> {
        let sheet = sheet_of(self.workbook, address)?;

        for &named in address.areas() {
            if !sheet.cells.covers(named) {
                let message = format!("{address} reaches past the end of the sheet.");
                let problem = Problem::new(ProblemCode::OutsideSheet, message);
                return Err(Box::new(problem.at(address.clone())));
            }

            let merges = self.merges_grown_from(&sheet.sheet_id, named);
            let is_merged = |merge: &Merge| merge.area.area() == merges.area;
            match MergeArea::new(merges.area) {
                Some(merged) if !merges.inside.iter().any(is_merged) => {
                    self.merge(&sheet, merged, merges.inside)?;
                }
                _ => {
                    let message = format!("There is nothing to merge in {address}.");
                    self.report(Problem::new(ProblemCode::NoChange, message).at(address.clone()));
                }
            }
        }

        Ok(())
    }

    /// A merge that sticks out of the area makes it larger, and can then meet others.
    fn merges_grown_from(&self, sheet_id: &SheetId, named: Area) -> GrownArea {
        let mut area = named;
        loop {
            let found = self
                .workbook
                .objects_on(sheet_id, ObjectType::Merge, &[area]);
            let inside: Vec<_> = found.into_iter().filter_map(merge).collect();
            let grown = inside
                .iter()
                .fold(area, |all, own| all.joined_with(own.area.area()));

            if grown == area {
                return GrownArea { area, inside };
            }
            area = grown;
        }
    }

    fn merge(
        &mut self,
        sheet: &EditedSheet,
        merged: MergeArea,
        merges_inside: Vec<Merge>,
    ) -> Result<(), Refusal> {
        let area = merged.area();
        let target = Target { sheet, area };
        self.check_size(&target)?;

        let open = self.ask_locks(&target).open();
        if !open.iter().any(|cells| cells.area() == area) {
            // Only a part could be merged. The refusal is reported already.
            return Ok(());
        }

        // The covered cells lose their formats.
        let given = &self.options.permissions;
        let (formats, problems) = RestylableCells::ask(&target, self.workbook, given, false);
        self.refuse(problems);
        let Some(formatted) = formats.iter().find(|cells| cells.cells().area == area) else {
            return Ok(());
        };

        let place = ObjectPlace::on_sheet(sheet.clone());
        for cells in self.writable(&target, open)? {
            self.check_loaded(&target, cells.open().cells())?;
            for old in &merges_inside {
                self.keep_object(
                    &place,
                    EditedObject::Removed(DocumentObject::Merge(old.clone())),
                );
            }
            self.leave_one_cell(&target, &place, merged, (&cells, formatted))?;
        }

        let id = self.workbook.new_object_id();
        let new = Merge { id, area: merged };
        self.keep_object(&place, EditedObject::New(DocumentObject::Merge(new)));
        Ok(())
    }

    /// Everything is decided on the cells as they are, so the others go first, and then the
    /// content that stays moves to the corner.
    fn leave_one_cell(
        &mut self,
        target: &Target<'_>,
        place: &ObjectPlace,
        merged: MergeArea,
        (cells, formatted): (&WritableCells, &RestylableCells),
    ) -> Result<(), Refusal> {
        let corner = merged.first();
        let first_content = self.workbook.first_content(cells.open().cells());
        let kept = first_content.unwrap_or(corner);
        let reference = target.reference(merged.area());
        let covered = merged
            .area()
            .without_all(&[corner, kept].map(|at| Area::new(at, at)));

        self.remove_notes_and_links(target, place, &covered)?;
        let mut is_written = false;
        for &area in &covered {
            let part = allowed(cells.part(area), &reference)?;
            let styles = self
                .workbook
                .styles_after(part.open().cells(), None)
                .ok_or_else(|| not_possible(EditAction::MergeCells))?;
            if !styles.changes_nothing() {
                let plain = allowed(formatted.restyle(styles), &reference)?;
                self.list.changes.push(plain);
                is_written = true;
            }
            if self.workbook.first_content(part.open().cells()).is_some() {
                self.list.changes.push(part.clear());
                is_written = true;
            }
        }

        if kept != corner {
            let moved = allowed(cells.move_cell(kept, corner), &reference)?;
            self.list.changes.push(moved);
            is_written = true;
        }
        if is_written {
            self.list.written_cells.push(reference);
        }
        Ok(())
    }

    fn remove_notes_and_links(
        &mut self,
        target: &Target<'_>,
        place: &ObjectPlace,
        covered: &[Area],
    ) -> Result<(), Refusal> {
        let sheet_id = &target.sheet.sheet_id;
        for note in self
            .workbook
            .objects_on(sheet_id, ObjectType::Note, covered)
        {
            self.keep_object(place, EditedObject::Removed(note));
        }

        let links = self
            .workbook
            .objects_on(sheet_id, ObjectType::Link, covered);
        for link in links.into_iter().filter_map(link) {
            let own = link.areas.as_slice().iter();
            let left: Vec<_> = own.flat_map(|area| area.without_all(covered)).collect();
            let before = DocumentObject::Link(link.clone());
            if left.is_empty() {
                self.keep_object(place, EditedObject::Removed(before));
                continue;
            }

            let areas = Areas::new(left).ok_or_else(|| {
                let message = "A link would be on too many separate areas.";
                Box::new(
                    Problem::new(ProblemCode::NoRoom, message).at(target.reference(target.area)),
                )
            })?;
            let after = DocumentObject::Link(link.with_areas(areas));
            if let Some(patch) = ObjectPatch::between(place.scope().clone(), &before, after.into())
            {
                self.keep_object(place, EditedObject::Changed { before, patch });
            }
        }

        Ok(())
    }
}

/// An area that no merge sticks out of, with the merges in it.
struct GrownArea {
    area: Area,
    inside: Vec<Merge>,
}

fn merge(object: DocumentObject) -> Option<Merge> {
    if let DocumentObject::Merge(own) = object {
        Some(own)
    } else {
        None
    }
}

fn link(object: DocumentObject) -> Option<Link> {
    if let DocumentObject::Link(own) = object {
        Some(own)
    } else {
        None
    }
}
