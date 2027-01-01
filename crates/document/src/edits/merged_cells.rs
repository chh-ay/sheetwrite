//! New content on merged cells, with the result that Excel gives. Only the first cell of a
//! merge can hold some: the others are left out, or the merge goes.

use sheetwrite_base::Area;

use crate::address::A1Reference;
use crate::block_area::cells_of;
use crate::edits::cell_input::CellInput;
use crate::edits::locks::allowed_change::{AllowedChange, EditedObject};
use crate::edits::merge_plan::merge;
use crate::edits::plan::Planner;
use crate::edits::target::{Refusal, Target};
use crate::edits::validation::NewContent;
use crate::edits::workbook::EditedSheet;
use crate::merge::Merge;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::problem::{Problem, ProblemCode};

/// What comes onto cells that can be merged.
#[derive(Clone, Copy)]
pub(super) enum Brought<'a> {
    /// Values of their own for each cell, so the caller hears about those left out.
    Values(NewContent<'a>),
    /// The same text for every cell. Nobody misses it under a merge that shows it.
    Typed,
    /// One whole cell, which goes onto one merge as onto one cell.
    OneCell,
    /// Whole cells, which take every merge apart that they meet.
    Cells,
    /// Content without its formats. Excel refuses it on merged cells.
    OnlyContent,
}

/// The cells of a target, by whether a merge that stays covers them.
pub(super) struct ByMerges {
    pub(super) shown: Vec<Area>,
    pub(super) covered: Vec<Area>,
}

impl Planner<'_> {
    /// To be asked before the locks: a cell that isn't written needs none.
    pub(super) fn by_merges(
        &mut self,
        target: &Target<'_>,
        brought: Brought<'_>,
    ) -> Result<ByMerges, Refusal> {
        let sheet = target.sheet;
        let met = self
            .workbook
            .objects_on(&sheet.sheet_id, ObjectType::Merge, &[target.area]);
        let mut staying: Vec<Merge> = met.into_iter().filter_map(merge).collect();

        match brought {
            Brought::Values(_) | Brought::Typed => {}
            Brought::OneCell if matches!(staying.as_slice(), [only] if only.area.area().covers(target.area)) =>
                {}
            Brought::OneCell | Brought::Cells => self.take_apart(sheet, &mut staying),
            Brought::OnlyContent => {
                if let Some(first) = staying.first() {
                    let place = target.reference(first.area.area());
                    let message = format!("{place} is merged, so content alone can't go there.");
                    let problem = Problem::new(ProblemCode::SplitsMerge, message).at(place);
                    return Err(Box::new(problem));
                }
            }
        }

        let covered: Vec<Area> = staying
            .iter()
            .flat_map(|own| {
                let corner = own.area.first();
                own.area.area().without(Area::new(corner, corner))
            })
            .filter_map(|area| area.intersection(target.area))
            .collect();
        if let Brought::Values(content) = brought {
            self.report_covered(target, &covered, content);
        }

        Ok(ByMerges {
            shown: target.area.without_all(&covered),
            covered,
        })
    }

    /// Leaves the merges in the list that a lock keeps, and reports why.
    fn take_apart(&mut self, sheet: &EditedSheet, merges: &mut Vec<Merge>) {
        let given = &self.options.permissions;
        let mut closed = Vec::new();
        merges.retain(|own| {
            let removed = EditedObject::Removed(DocumentObject::Merge(own.clone()));
            let asked = AllowedChange::object(Some(sheet), removed, self.workbook, given);
            let stays = asked.is_err();
            match asked {
                Ok(allowed) => self.list.changes.push(allowed.change),
                Err(problems) => closed.extend(problems),
            }
            stays
        });
        self.refuse(closed);
    }

    /// Somebody typed into nothing but covered cells, so their text went nowhere.
    pub(super) fn report_all_covered(&mut self, sheet: &EditedSheet, address: &A1Reference) {
        let sheet_id = &sheet.sheet_id;
        let merges = self
            .workbook
            .objects_on(sheet_id, ObjectType::Merge, address.areas());
        let Some(first) = merges.into_iter().find_map(merge) else {
            return;
        };
        let merged = A1Reference::new(Some(&sheet.name), first.area.area());
        let message =
            format!("{address} is covered by the merged cells {merged}, so nothing is written.");
        self.report(Problem::new(ProblemCode::UnderMerge, message).at(address.clone()));
    }

    fn report_covered(&mut self, target: &Target<'_>, covered: &[Area], content: NewContent<'_>) {
        let NewContent::Values(value_at) = content else {
            return;
        };
        for &area in covered {
            let is_lost = |at| !matches!(value_at(at), None | Some(CellInput::Blank));
            if cells_of(area).any(is_lost) {
                let place = target.reference(area);
                let message = format!("{place} is under a merge, so nothing is written there.");
                self.report(Problem::new(ProblemCode::UnderMerge, message).at(place));
            }
        }
    }
}
