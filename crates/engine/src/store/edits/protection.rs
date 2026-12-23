//! Which cells protected ranges close to the operations that the app makes itself.

use sheetwrite_base::{Area, CellPos};
use sheetwrite_document::{
    from_json, refused_changes, refused_changes_answer, BlockSize, Document, DocumentObject,
    EditedSheet, Formula, FormulaReferences, LockState, ObjectScope, ObjectType, Permissions,
    ProtectedRange, ProtectedWorkbook, SheetId, Touch, TouchedCells,
};

use crate::cell_area::area_between;
use crate::convert::u32_from_usize;
use crate::sheet_handle::SheetHandle;
use crate::store::object_formulas::ObjectFormulas;
use crate::store::CellStore;

/// The numbers of one [`TouchedCells`]: the operation, what it does, the sheet, and
/// the first and last row and column. A cut has a second entry for its target.
const TOUCHED_STRIDE: usize = 7;

const WRITE: u32 = 0;
const REMOVE: u32 = 1;
const MOVE_LINES: u32 = 2;
const SORT: u32 = 3;
const CUT: u32 = 4;

struct ProtectionView<'w> {
    store: &'w CellStore,
    permissions: &'w Permissions,
    formulas: ObjectFormulas<'w>,
}

impl ProtectedWorkbook for ProtectionView<'_> {
    fn protected_ranges(&self, sheet_id: &SheetId) -> Vec<&ProtectedRange> {
        protected_ranges_on(self.store.objects.document(), sheet_id)
    }

    fn permissions(&self) -> &Permissions {
        self.permissions
    }

    fn formula_references(&self) -> &dyn FormulaReferences {
        &self.formulas
    }

    fn names_all_it_reads(&self, formula: &Formula) -> bool {
        self.store.names_all_it_reads(formula)
    }

    fn is_same_across_row(&self, formula: &Formula) -> bool {
        self.store.is_same_across_row(formula)
    }

    fn lock_states(
        &self,
        sheet_id: &SheetId,
        lock: &Formula,
        written_at: CellPos,
        areas: &[Area],
    ) -> Vec<LockState> {
        let sheet = self.store.tabs.with_id(sheet_id);
        let place = (written_at.row.index(), written_at.col.index());
        sheet.map_or_else(Vec::new, |handle| {
            self.store.lock_states(handle, lock, place, areas)
        })
    }
}

pub(super) fn protected_ranges_on<'d>(
    document: &'d Document,
    sheet_id: &SheetId,
) -> Vec<&'d ProtectedRange> {
    let scope = ObjectScope::Sheet(sheet_id.clone());
    let objects = document.objects().iter(&scope, ObjectType::ProtectedRange);

    objects
        .filter_map(|object| {
            let DocumentObject::ProtectedRange(range) = object else {
                return None;
            };
            Some(range)
        })
        .collect()
}

impl CellStore {
    pub(super) fn edited_sheet(&self, handle: SheetHandle) -> Option<EditedSheet> {
        let cells = &self.sheets.get(handle.index())?.cells;

        Some(EditedSheet {
            sheet_id: self.tabs.id(handle)?.clone(),
            name: self.tabs.names()[handle].clone(),
            size: BlockSize::new(
                u32_from_usize(cells.row_count()),
                u32_from_usize(cells.n_cols()),
            )?,
        })
    }

    /// Which of the cells that operations touch the holder of `permissions`, a JSON
    /// list, may not change. See [`refused_changes_answer`] for the answer and
    /// [`TOUCHED_STRIDE`] for `touched`. `None` when all may be changed.
    pub fn refused_changes(&mut self, touched: &[u32], permissions: &str) -> Option<String> {
        // A lock must not take a formula without a result for a blank cell.
        self.recompute_changed();

        // A list that can't be read gives no permission.
        let held: Permissions = from_json(permissions).unwrap_or_default();
        let entries = touched.as_chunks::<TOUCHED_STRIDE>().0;
        let mut sheets: Vec<(u32, EditedSheet)> = Vec::new();
        for &[_, _, raw, ..] in entries {
            if !sheets.iter().any(|&(known, _)| known == raw) {
                let sheet = self.edited_sheet(SheetHandle::from_raw(raw));
                sheets.extend(sheet.map(|found| (raw, found)));
            }
        }

        let place =
            |&[_, _, raw, first_row, first_column, last_row, last_column]: &[u32;
                  TOUCHED_STRIDE]| {
                let (_, sheet) = sheets.iter().find(|&&(known, _)| known == raw)?;
                let area = area_between((first_row, first_column), (last_row, last_column))?;
                Some((sheet, area))
            };
        let mut cells = Vec::with_capacity(entries.len());
        let mut left = entries.iter();
        while let Some(entry) = left.next() {
            let touch = match entry[1] {
                WRITE => Some(Touch::Write),
                REMOVE => Some(Touch::Remove),
                MOVE_LINES => Some(Touch::MoveLines),
                SORT => Some(Touch::Sort),
                CUT => left
                    .next()
                    .and_then(place)
                    .map(|(target_sheet, target)| Touch::Cut {
                        target_sheet,
                        target,
                    }),
                _ => None,
            };
            cells.extend(
                place(entry)
                    .zip(touch)
                    .map(|((sheet, area), touch)| TouchedCells {
                        operation: entry[0],
                        sheet,
                        area,
                        touch,
                    }),
            );
        }

        let view = ProtectionView {
            store: self,
            permissions: &held,
            formulas: self.object_formulas(),
        };
        refused_changes_answer(&refused_changes(&cells, &view, &Permissions::default()))
    }
}

#[cfg(test)]
mod tests;
