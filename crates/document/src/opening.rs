//! The long lists of a sheet that is opened. Places come as numbers, so an object costs no
//! JSON of its own and no undo is written.

use sheetwrite_base::{CellPos, Col, Row};

use crate::document::Document;
use crate::ids::{ObjectId, ObjectScope, SheetId};
use crate::moved_cells::MadeBy;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::shared::SharedObject;
use crate::object::DocumentObject;
use crate::spill_holder::SpillHolder;

impl Document {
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

/// The zeros keep the ids in the order in which they were counted.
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
