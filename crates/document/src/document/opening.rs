//! The long lists of a sheet that is opened. Places come as numbers and texts as
//! one list, so an object costs no JSON of its own and no undo is written.

use std::collections::BTreeSet;

use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Row;

use crate::cells::merge::Merge;
use crate::cells::merge::MergeArea;
use crate::cells::note::Note;
use crate::cells::note::NoteText;
use crate::cells::spill_holder::SpillHolder;
use crate::document::checks::merges_on;
use crate::document::ids::ObjectId;
use crate::document::ids::ObjectScope;
use crate::document::ids::SheetId;
use crate::document::object::change::ObjectChanges;
use crate::document::object::change::ObjectKey;
use crate::document::object::shared::SharedObject;
use crate::document::object::DocumentObject;
use crate::document::objects::Objects;
use crate::document::Document;
use crate::edit::moved_cells::MadeBy;
use crate::record::{from_json, write_list, Input, Record};

impl Document {
    /// Adds notes with ids that count up from `first_id`. `cells` holds the row and
    /// column of each, `texts` is a JSON list, and `shown` holds the positions of
    /// those that are always shown, in order. Returns `false`, adding none, when
    /// one can't be there.
    pub fn open_notes(
        &mut self,
        sheet_id: &SheetId,
        first_id: u32,
        cells: &[u32],
        texts: &str,
        shown: &[u32],
    ) -> bool {
        let Ok(Texts(note_texts)) = from_json(texts) else {
            return false;
        };

        let (places, rest) = cells.as_chunks::<2>();
        if !rest.is_empty() || places.len() != note_texts.len() {
            return false;
        }

        let mut next_shown = shown.iter().peekable();
        let mut positions = 0..;
        let notes = places.iter().zip(note_texts).map(|(&[row, column], text)| {
            let position = positions.next();
            Some(DocumentObject::Note(Note {
                id: counted_id(first_id, position?)?,
                cell: cell(row, column)?,
                text,
                is_shown: next_shown
                    .next_if(|&&other| Some(other) == position)
                    .is_some(),
            }))
        });

        self.open(sheet_id, notes.collect())
    }

    /// [`Self::open_notes`] for merges. `areas` holds the first row and column and
    /// the last row and column of each.
    pub fn open_merges(&mut self, sheet_id: &SheetId, first_id: u32, areas: &[u32]) -> bool {
        let Some(places) = areas_from(areas) else {
            return false;
        };
        let merges = (0..).zip(places).map(|(position, area)| {
            Some(DocumentObject::Merge(Merge {
                id: counted_id(first_id, position)?,
                area: MergeArea::new(area)?,
            }))
        });

        self.open(sheet_id, merges.collect())
    }

    /// Marks the formulas in `cells`, each a row and a column, as holders of their spills. Returns
    /// `false`, marking none, when one can't be there.
    pub fn open_spill_holders(&mut self, sheet_id: &SheetId, cells: &[(u32, u32)]) -> bool {
        let holders = (0..).zip(cells).map(|(position, &(row, column))| {
            Some(DocumentObject::SpillHolder(SpillHolder {
                id: counted_id(0, position)?,
                cell: cell(row, column)?,
            }))
        });

        self.open(sheet_id, holders.collect())
    }

    fn open(&mut self, sheet_id: &SheetId, objects: Option<Vec<DocumentObject>>) -> bool {
        let Some(in_order_of_ids) = objects else {
            return false;
        };

        let scope = ObjectScope::Sheet(sheet_id.clone());
        let mut changes = ObjectChanges::default();
        for object in in_order_of_ids {
            let key = ObjectKey::of(&object, &scope);
            changes.push(key, Some(SharedObject::from(object)));
        }

        self.change_tabs_and_objects(Vec::new(), changes, MadeBy::Peer)
            .is_ok()
    }
}

/// Which merges of a sheet go because they meet a table, for a file that is read before
/// there is a document. Areas are first row and column, last row and column. `None`
/// when one can't be there.
#[must_use]
pub fn positions_of_merges_on_tables(tables: &[u32], merges: &[u32]) -> Option<Vec<u32>> {
    let scope = ObjectScope::Workbook;
    let merged = areas_from(merges)?;
    let mut ids = Vec::with_capacity(merged.len());
    let mut opened = ObjectChanges::default();
    for (position, area) in (0..).zip(merged) {
        let id = counted_id(0, position)?;
        let merge = DocumentObject::Merge(Merge {
            id: id.clone(),
            area: MergeArea::new(area)?,
        });
        opened.push(
            ObjectKey::of(&merge, &scope),
            Some(SharedObject::from(merge)),
        );
        ids.push(id);
    }

    let mut objects = Objects::default();
    objects.apply(opened);
    let areas = areas_from(tables)?.into_iter();
    let leaving: BTreeSet<_> = areas
        .flat_map(|area| merges_on(&objects, &scope, area))
        .map(|key| key.id)
        .collect();

    let positions = (0..).zip(&ids).filter(|(_, id)| leaving.contains(id));
    Some(positions.map(|(position, _)| position).collect())
}

fn areas_from(numbers: &[u32]) -> Option<Vec<Area>> {
    let (areas, rest) = numbers.as_chunks::<4>();
    let read = |&[row, column, last_row, last_column]: &[u32; 4]| {
        Some(Area::new(cell(row, column)?, cell(last_row, last_column)?))
    };

    rest.is_empty()
        .then(|| areas.iter().map(read).collect::<Option<Vec<_>>>())
        .flatten()
}

/// As `next_id` of `sheet-objects.ts` counts: the zeros keep the ids in order.
fn counted_id(first: u32, position: u32) -> Option<ObjectId> {
    let number = first.checked_add(position)?;
    ObjectId::new(&format!("{number:012}"))
}

fn cell(row: u32, column: u32) -> Option<CellPos> {
    Some(CellPos {
        row: Row::new(row)?,
        col: Col::new(column)?,
    })
}

struct Texts(Vec<NoteText>);

impl Record for Texts {
    fn read(input: &mut Input<'_, '_>) -> Self {
        Self(input.list(ObjectChanges::COUNT_MAX))
    }

    fn write(&self, out: &mut String) {
        write_list(out, &self.0);
    }
}

#[cfg(test)]
mod tests;
