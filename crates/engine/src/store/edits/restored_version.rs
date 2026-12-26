//! An older version of a workbook, as a restore asks about it.

use rustc_hash::FxHashMap;
use sheetwrite_base::Axis;
use sheetwrite_document::{
    AskedDifferences as Asked, Change, ChangeRefusal, DocumentDifference, KeptLines, NotRestored,
    ObjectType, OlderVersion, SheetId,
};

use super::open_workbook::OpenWorkbook;
use crate::calc::is_external_sheet;
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::store::names::Bindings;
use crate::store::pivots::PivotRegistry;
use crate::store::CellStore;
use crate::types::KIND_EMPTY;

/// Of a sheet, the rows or columns that both versions have. Only a hint: a wrong one never gives
/// wrong cells. But what moved with an inserted row, such as a note, is only back with the right
/// one, and a sheet that forbids deleting rows refuses it.
pub type KeptLinesOfSheets = FxHashMap<(SheetId, Axis), Vec<KeptLines>>;

pub(crate) struct RestoredVersion<'v> {
    pub(crate) store: &'v CellStore,
    pub(crate) kept: &'v KeptLinesOfSheets,
}

impl OlderVersion<OpenWorkbook<'_>> for RestoredVersion<'_> {
    fn sheet_ids(&self) -> Vec<SheetId> {
        let tabs = self.store.objects.document().tabs().as_slice();
        tabs.iter().map(|tab| tab.sheet_id.clone()).collect()
    }

    fn lines_as_before(
        &self,
        workbook: &OpenWorkbook<'_>,
        sheet_id: &SheetId,
        axis: Axis,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        let Some(kept) = self.kept.get(&(sheet_id.clone(), axis)) else {
            return Ok(Vec::new());
        };
        workbook.read(|store| store.lines_as_in(self.store, sheet_id, axis, kept))
    }

    fn document_difference(&self, workbook: &OpenWorkbook<'_>) -> DocumentDifference {
        workbook.read(|store| {
            let document = store.objects.document();
            document.difference_to(self.store.objects.document())
        })
    }

    fn other_differences(&self, workbook: &OpenWorkbook<'_>, asked: Asked) -> Vec<NotRestored> {
        workbook.read(|store| store.differences_beside_cells(self.store, asked))
    }

    fn cells_as_before(
        &self,
        workbook: &mut OpenWorkbook<'_>,
        sheet_id: &SheetId,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        workbook.read_results(|store| store.cells_as_in(self.store, sheet_id))
    }
}

impl CellStore {
    /// Everything but the document and the cells of its tabs. Taken apart without `..`, so that
    /// a new field doesn't compile before it is compared, or left out with the reason why
    /// nobody can see that it differs. What is compared stands in one of two lists: what moves with
    /// lines, and what no line can change.
    fn differences_beside_cells(&self, version: &Self, asked: Asked) -> Vec<NotRestored> {
        let Self {
            sheets: _, // their cells are compared one by one, their hidden rows below
            tabs,
            objects: _, // the document, compared by itself
            strings: _, // compared in the cells
            styles,
            text_users: _,        // shared with readers outside
            formula_slots: _,     // compared in the cells
            formula_results: _,   // only during a calculation
            recalculation: _,     // begins anew with each edit
            graph: _,             // follows from the formulas
            conditional_rules: _, // a copy for painting, which its owner sends again
            custom_functions: _,  // of the program, not of the workbook
            regex_patterns: _,    // compiled again when needed
            edit: _,              // counts edits
            unsaved_before: _,    // only during an edit
            _formula_templates: _,
            bindings: Bindings { names, tables },
            time: _,   // each edit reads the clock anew
            random: _, // each calculation draws anew
            limits: _, // of the program, not of the workbook
            circular,
            keeps_spill_holders: _,  // only during an edit
            spill_holder_changes: _, // the marks themselves are in the document
            pivots,
            relationships,
            stored_tables,
        } = self;

        let (sheet_names, version_names) = (tabs.names(), version.tabs.names());
        let others = &version.bindings;
        let has_other_names = !names.defines_the_same(sheet_names, &others.names, version_names);
        let has_other_tables =
            tables.in_words(sheet_names) != others.tables.in_words(version_names);
        let has_other_pivots =
            !PivotRegistry::defines_the_same(pivots.as_deref(), version.pivots.as_deref());
        let mut found = Vec::new();
        let mut add = |is_different: bool, kind| found.extend(is_different.then_some(kind));
        add(
            has_other_names,
            NotRestored::Object(ObjectType::DefinedName),
        );
        add(has_other_tables, NotRestored::Object(ObjectType::Table));
        add(has_other_pivots, NotRestored::Object(ObjectType::Pivot));
        add(self.hides_other_rows(version), NotRestored::HiddenRows);
        if asked == Asked::WhatMovesWithLines {
            return found;
        }

        let has_other_sheets =
            !tabs.all_have_ids() || !version.tabs.all_have_ids() || !tabs.same_order(&version.tabs);
        let has_other_model =
            *relationships != version.relationships || *stored_tables != version.stored_tables;
        let has_other_limits = circular.limits() != version.circular.limits();
        let has_other_links = self.linked_cells() != version.linked_cells();
        add(has_other_sheets, NotRestored::Tabs);
        add(has_other_model, NotRestored::DataModel);
        add(
            styles.plain() != version.styles.plain(),
            NotRestored::PlainStyle,
        );
        add(has_other_limits, NotRestored::CalculationSettings);
        add(has_other_links, NotRestored::LinkedValues);
        found
    }

    /// A filter hides the rows that didn't fit when it was applied, so the same filter can
    /// hide others.
    fn hides_other_rows(&self, version: &Self) -> bool {
        self.tabs.order().iter().any(|&sheet| {
            let SheetData {
                cells: _,    // compared one by one
                formulas: _, // likewise
                spill: _,    // follows from the formulas
                visibility,
            } = &self.sheets[sheet];
            let sheet_id = self.tabs.id(sheet);
            let there = sheet_id.and_then(|id| version.tabs.with_id(id));
            there.is_some_and(|other| *visibility != version.sheets[other].visibility)
        })
    }

    /// The saved values of linked workbooks, whose sheets are no tabs.
    fn linked_cells(&self) -> Vec<(&str, Vec<LinkedCell>)> {
        let names = SheetHandle::enumerate(self.tabs.names().iter());
        let linked = names.filter(|(_, name)| is_external_sheet(name));
        let mut found: Vec<_> = linked
            .map(|(sheet, name)| (name.as_str(), self.cells_of_linked(sheet)))
            .collect();
        found.sort_unstable_by_key(|(name, _)| *name);
        found
    }

    fn cells_of_linked(&self, sheet: SheetHandle) -> Vec<LinkedCell> {
        let cells = &self.sheets[sheet].cells;
        let (row_count, column_count) = (cells.row_count(), cells.n_cols());
        let places =
            (0..row_count).flat_map(|row| (0..column_count).map(move |column| (row, column)));
        let shown = places.map(|(row, column)| {
            let cell = self.get_cell(sheet.raw(), row, column);
            LinkedCell {
                place: (row, column),
                kind: cell.kind(),
                number: cell.num().to_bits(),
                text: cell.string(),
            }
        });
        shown.filter(|cell| cell.kind != KIND_EMPTY).collect()
    }
}

#[derive(PartialEq, Eq)]
struct LinkedCell {
    place: (usize, usize),
    kind: u8,
    number: u64,
    text: Option<String>,
}
