//! Sheets that a change of the document adds, removes, renames or puts in another place.
//!
//! The document decides first. The cells and formulas follow it, so a refusal leaves
//! everything as it was.

use rustc_hash::FxHashMap;
use sheetwrite_base::{Axis, CellPos};
use sheetwrite_document::{
    BlockParts, CellChange, ChangeRefusal, DocumentChanges, InPlaceChange, MadeBy, NoRoom, SheetId,
    Tab, TabChange,
};

use crate::calc::{invalidate_sheet_refs, SheetNameKey};
use crate::cell_area::cell_at;
use crate::convert::usize_from_u32;
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::store::names::from_document::{names_among, ChangedName};
use crate::store::tables::WithoutTable;
use crate::store::tabs::RemovedSheet;
use crate::store::CellStore;

/// Of a sheet that was never here. Nobody gives a size, and the sheet grows.
const NEW_SHEET_ROWS: usize = 1000;
const NEW_SHEET_COLUMNS: usize = 26;

/// The cells of the sheets to add. Making them can fail, so it comes first.
type NewSheets = FxHashMap<SheetId, SheetData>;

impl CellStore {
    /// Returns what undoes it: the document's part, then the cells and formulas.
    pub(super) fn make_tab_changes(
        &mut self,
        changes: &DocumentChanges,
        made_by: MadeBy,
        without: WithoutTable,
    ) -> Result<Vec<InPlaceChange>, ChangeRefusal> {
        let mut lost = Vec::new();
        let mut new_sheets = NewSheets::default();
        for change in &changes.tabs {
            match change {
                TabChange::Add { tab, .. } => {
                    let cells = self.cells_for(&tab.sheet_id)?;
                    new_sheets.insert(tab.sheet_id.clone(), cells);
                    lost.extend(self.formulas_awaiting(tab.name.key())?);
                }
                TabChange::Rename { name, .. } => {
                    lost.extend(self.formulas_awaiting(name.key())?);
                }
                TabChange::Remove { sheet_id } => lost.extend(self.lost_with(sheet_id)?),
                TabChange::Move { .. } | TabChange::Show { .. } | TabChange::Paint { .. } => {}
            }
        }

        lost.extend(self.formulas_over_sheets(&changes.tabs)?);

        let undo = self
            .change_document_with_tabs(changes.clone(), made_by)
            .map_err(ChangeRefusal::Document)?;
        let names = names_among(&undo.objects_before());
        for change in &changes.tabs {
            self.follow_tab(change, &mut new_sheets, &names);
        }
        self.follow_order_of_tabs();
        let lost_formulas = self.document_changed(&undo, without);
        for change in &changes.tabs {
            if let TabChange::Add { tab, .. } = change {
                self.read_hidden_rows_of(&tab.sheet_id);
            }
        }

        let mut all = vec![InPlaceChange::Objects(undo)];
        all.append(&mut lost);
        all.extend(self.formulas_back(lost_formulas)?);
        Ok(all)
    }

    fn lost_with(&self, sheet_id: &SheetId) -> Result<Vec<InPlaceChange>, ChangeRefusal> {
        // The document refuses to remove a sheet that isn't there.
        let Some(sheet) = self.tabs.with_id(sheet_id) else {
            return Ok(Vec::new());
        };

        let mut lost = self.cells_of_sheet(sheet)?;
        lost.append(&mut self.formulas_reading(sheet)?);
        Ok(lost)
    }

    /// A sheet that comes back has the size that it had.
    #[expect(
        clippy::map_err_ignore,
        reason = "it is too large to hold, nothing else"
    )]
    fn cells_for(&self, sheet_id: &SheetId) -> Result<SheetData, ChangeRefusal> {
        let before = self.tabs.place_before_removal(sheet_id);
        let (n_cols, row_count) = before.map_or((NEW_SHEET_COLUMNS, NEW_SHEET_ROWS), |sheet| {
            (sheet.n_cols, sheet.row_count)
        });

        self.new_sheet_data(n_cols, row_count, None)
            .map_err(|_| ChangeRefusal::NoRoom(NoRoom::Memory))
    }

    /// `names` are the ones that the document has changed along.
    fn follow_tab(
        &mut self,
        change: &TabChange,
        new_sheets: &mut NewSheets,
        names: &[ChangedName],
    ) {
        match change {
            TabChange::Add { tab, .. } => {
                if let Some(cells) = new_sheets.remove(&tab.sheet_id) {
                    self.put_sheet_in(tab, cells);
                }
            }
            TabChange::Remove { sheet_id } => {
                if let Some(sheet) = self.tabs.with_id(sheet_id) {
                    self.remove_cells_of_sheet(sheet, sheet_id, names);
                }
            }
            TabChange::Rename { sheet_id, name } => {
                if let Some(sheet) = self.tabs.with_id(sheet_id) {
                    let key = name.key().clone();
                    self.rename_in_formulas(sheet, sheet_id.clone(), name.as_str(), key);
                    self.bind_names_to_sheet(name.as_str());
                }
            }
            TabChange::Move { .. } | TabChange::Show { .. } | TabChange::Paint { .. } => {}
        }
    }

    /// The sheet gets the handle again that it had before it was removed.
    pub(crate) fn put_sheet_in(&mut self, tab: &Tab, cells: SheetData) -> SheetHandle {
        let earlier = self.tabs.place_before_removal(&tab.sheet_id);
        let sheet = if let Some(place) = earlier.map(|before| before.sheet) {
            self.sheets[place] = cells;
            self.tabs.bring_back(place);
            place
        } else {
            self.sheets.push(cells);
            self.tabs.add()
        };

        let (name, key) = (tab.name.as_str(), tab.name.key().clone());
        self.tabs.rename(sheet, tab.sheet_id.clone(), name, key);
        self.bind_pending_sheet_formulas(name);
        self.bind_names_to_sheet(name);
        sheet
    }

    /// The same for a sheet that is no tab, once the caller has taken care of what reads it.
    pub(in crate::store) fn remove_cells_of_sheet(
        &mut self,
        sheet: SheetHandle,
        sheet_id: &SheetId,
        names: &[ChangedName],
    ) {
        let cells = &self.sheets[sheet].cells;
        let (n_cols, row_count) = (cells.n_cols(), cells.row_count());
        let taken = self.take_sheet_out(sheet, names);
        let place = RemovedSheet {
            sheet,
            n_cols,
            row_count,
            kept: Some(Box::new(taken.kept)),
        };
        self.tabs.keep_place_of(sheet_id.clone(), place);

        if !taken.names.is_empty() {
            self.rebind_name_users(&taken.names);
            self.mark_all_formulas_dirty();
        }
        self.strings.request_collection();
    }

    /// The edit is taken back, and these sheets are there again.
    pub(super) fn restore_kept_sheets(&mut self) {
        for (sheet, kept) in self.tabs.take_kept_sheets() {
            self.put_kept_sheet_back(sheet, kept);
        }
    }

    /// Without the sheets that an edit added before it was taken back.
    pub(super) fn forget_added_sheets(&mut self, count_before: usize) {
        self.sheets.truncate(count_before);
        self.tabs.shorten_to(count_before);
        self.tabs.forget_kept_sheets();
    }

    fn bind_names_to_sheet(&mut self, name: &str) {
        if self.bind_names_awaiting_sheet(name) {
            self.mark_all_formulas_dirty();
        }
    }

    fn mark_all_formulas_dirty(&mut self) {
        for data in &mut self.sheets {
            data.formulas.mark_all_dirty();
        }
    }

    fn follow_order_of_tabs(&mut self) {
        let tabs = self.document().tabs().as_slice().iter();
        let order: Vec<u32> = tabs
            .filter_map(|tab| self.tabs.with_id(&tab.sheet_id))
            .map(SheetHandle::raw)
            .collect();
        let is_known = self.tabs.reorder(&order).is_some();
        debug_assert!(is_known, "the document and the engine have the same tabs");

        self.refresh_sheet_spans();
    }

    /// Everything that is stored in the sheet, without results.
    pub(in crate::store) fn cells_of_sheet(
        &self,
        sheet: SheetHandle,
    ) -> Result<Vec<InPlaceChange>, ChangeRefusal> {
        let cells = &self.sheets[sheet].cells;
        // What isn't loaded would come back as blank and be saved like that.
        if cells.is_datasource_paged() {
            return Err(ChangeRefusal::NotMadeHere);
        }

        let mut stored = cells.persisted_coordinates();
        stored.sort_unstable();
        let places: Vec<_> = stored
            .into_iter()
            .filter_map(|(row, column)| cell_at(row, column))
            .collect();
        self.as_they_are(sheet, &places, BlockParts::ContentAndStyles)
    }

    /// The formulas on other sheets that lose a reference with this one.
    fn formulas_reading(&self, sheet: SheetHandle) -> Result<Vec<InPlaceChange>, ChangeRefusal> {
        let mut all = Vec::new();
        for (own, data) in SheetHandle::enumerate(self.sheets.iter()) {
            if own == sheet || !self.is_live(own) {
                continue;
            }

            let formulas = data.formulas.iter(&self.formula_slots);
            let readers: Vec<_> = formulas
                .filter(|(_, entry)| {
                    let tree = entry.ast.as_ref();
                    tree.is_some_and(|ast| invalidate_sheet_refs(&mut ast.clone(), sheet))
                })
                .filter_map(|((row, column), _)| cell_at(row, column))
                .collect();
            all.extend(self.as_they_are(own, &readers, BlockParts::Content)?);
        }

        Ok(all)
    }

    /// The formulas with a reference such as `Jan:Mar!A1` that gets another end, because
    /// that sheet goes or moves out. The change back doesn't give them the old one.
    fn formulas_over_sheets(
        &self,
        changes: &[TabChange],
    ) -> Result<Vec<InPlaceChange>, ChangeRefusal> {
        let mut tabs = self.document().tabs().clone();
        // What the tabs refuse, the document refuses with them.
        if tabs.change(changes.to_vec()).is_err() {
            return Ok(Vec::new());
        }

        let kept = tabs.as_slice().iter();
        let order: Vec<_> = kept
            .filter_map(|tab| self.tabs.with_id(&tab.sheet_id))
            .collect();
        let mut all = Vec::new();
        for &sheet in &order {
            let changed = self.formulas_placed_by(&order, sheet).into_iter();
            let places: Vec<_> = changed
                .filter_map(|((row, column), _)| cell_at(row, column))
                .collect();
            all.extend(self.as_they_are(sheet, &places, BlockParts::Content)?);
        }

        Ok(all)
    }

    /// The formulas that wait for a sheet with this name, and read it from now on.
    fn formulas_awaiting(
        &self,
        name_key: &SheetNameKey,
    ) -> Result<Vec<InPlaceChange>, ChangeRefusal> {
        let mut places: FxHashMap<SheetHandle, Vec<CellPos>> = FxHashMap::default();
        for formula in self.formula_slots.unresolved_sheet_users(name_key) {
            let cell = self.formula_slots.location(formula);
            if let Some(at) = cell {
                let own = places.entry(at.sheet).or_default();
                own.extend(cell_at(at.row, at.column));
            }
        }

        let mut all = Vec::with_capacity(places.len());
        for (sheet, own) in places {
            all.extend(self.as_they_are(sheet, &own, BlockParts::Content)?);
        }
        Ok(all)
    }

    fn as_they_are(
        &self,
        sheet: SheetHandle,
        places: &[CellPos],
        parts: BlockParts,
    ) -> Result<Vec<InPlaceChange>, ChangeRefusal> {
        // A sheet without an id has nobody to undo a change on it.
        let Some(sheet_id) = self.tabs.id(sheet) else {
            return Ok(Vec::new());
        };

        // A list of single cells has a row for each, so it has at most a sheet's rows.
        places
            .chunks(usize_from_u32(Axis::Row.length()))
            .map(|some| {
                Ok(InPlaceChange::Cells(CellChange::ScatteredCells {
                    sheet: sheet_id.clone(),
                    cells: self.scattered_before(sheet, some.to_vec(), parts)?,
                }))
            })
            .collect()
    }
}
