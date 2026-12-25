use sheetwrite_document::{DocumentChanges, LineRuns, MadeBy, RowPatch, SettingsChange};

use super::CellStore;
use crate::sheet_handle::SheetHandle;
use crate::types::{CellKey, FormulaEntry};

impl CellStore {
    /// Takes the rows that the filters of a sheet keep, or `None` without a filter.
    /// Returns `false`, changing nothing, for a sheet that is gone and for rows out of
    /// order or past its end.
    pub fn set_filtered_rows(&mut self, sheet: u32, kept: Option<&[u32]>) -> bool {
        let handle = SheetHandle::from_raw(sheet);
        if !self.is_live(handle) {
            return false;
        }
        let data = &mut self.sheets[handle];
        let Ok(row_count) = u32::try_from(data.cells.row_count()) else {
            return false;
        };
        let Some(has_changed) = data.visibility.replace_filtered(kept, row_count) else {
            return false;
        };

        if has_changed {
            self.recalculate_hidden_row_readers(handle);
        }
        true
    }

    /// For a sheet that is opened. Returns `false`, changing nothing, for one that has no
    /// name yet.
    #[must_use]
    pub(crate) fn change_rows(&mut self, sheet: SheetHandle, patches: LineRuns<RowPatch>) -> bool {
        let Some(sheet_id) = self.tabs.id(sheet).cloned() else {
            return false;
        };
        let changes = DocumentChanges {
            settings: vec![(sheet_id, SettingsChange::Rows(patches))],
            ..DocumentChanges::default()
        };
        self.change_document(changes, MadeBy::Peer).is_ok()
    }

    /// Reads again which rows the document hides. The index that SUBTOTAL uses decides
    /// nothing itself.
    pub(crate) fn read_hidden_rows(&mut self, sheet: SheetHandle) {
        let settings = self
            .tabs
            .id(sheet)
            .and_then(|sheet_id| self.objects.document().settings(sheet_id));
        let rows = settings.into_iter().flat_map(|own| own.rows.iter());
        let hidden = rows
            .filter(|(_, its)| its.is_hidden)
            .map(|(lines, _)| (lines.first(), lines.last()));

        if self.sheets[sheet].visibility.replace_manual(hidden) {
            self.recalculate_hidden_row_readers(sheet);
        }
    }

    fn recalculate_hidden_row_readers(&mut self, sheet: SheetHandle) {
        let seeds = self.mark_hidden_row_readers_dirty(sheet);
        if !seeds.is_empty() && self.edit.is_idle() {
            self.recompute_seed_sheets(&seeds);
        }
    }

    pub fn reads_row_visibility(&self) -> bool {
        self.formula_slots.has_subtotals() || self.conditional_rules.has_formula_rules()
    }
}

impl CellStore {
    /// Returns the sheets with a SUBTOTAL or AGGREGATE that reads `sheet`. A volatile formula can
    /// reach any sheet through OFFSET or INDIRECT, so it counts as a reader.
    fn mark_hidden_row_readers_dirty(&mut self, sheet: SheetHandle) -> Vec<SheetHandle> {
        let reads_sheet = |entry: &FormulaEntry| {
            entry.volatile()
                || entry.reads.ranges.iter().any(|range| range.sheet == sheet)
                || entry.reads.cells.iter().any(|cell| cell.sheet == sheet)
        };

        let mut seeds = Vec::new();
        for (holder, data) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            let Some(keys) = data.formulas.subtotal_keys(&self.formula_slots) else {
                continue;
            };
            let readers: Vec<CellKey> = keys
                .filter(|&key| {
                    data.formulas
                        .get(key, &self.formula_slots)
                        .is_some_and(reads_sheet)
                })
                .collect();
            if readers.is_empty() {
                continue;
            }

            data.formulas.mark_cells_dirty(readers);
            seeds.push(holder);
        }
        seeds
    }
}
