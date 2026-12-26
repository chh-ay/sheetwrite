//! An older version of a workbook, as a restore asks about it.

use rustc_hash::FxHashMap;
use sheetwrite_base::Axis;
use sheetwrite_document::{
    Change, ChangeRefusal, KeptLines, NotRestored, ObjectType, OlderVersion, SheetId,
    VersionDifference,
};

use super::open_workbook::OpenWorkbook;
use crate::store::pivots::PivotRegistry;
use crate::store::CellStore;

/// Of a sheet, the rows or columns that both versions have. Only a hint: without it, or with a
/// wrong one, a restore writes more cells and gives the same.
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

    fn difference_from(&self, workbook: &OpenWorkbook<'_>) -> VersionDifference {
        workbook.read(|store| store.difference_to(self.store))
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
    /// Names, pivots and the data model aren't objects of the document yet, so they are
    /// compared here.
    fn difference_to(&self, version: &Self) -> VersionDifference {
        let document = self.objects.document();
        let found = document.difference_to(version.objects.document());
        let mut difference = VersionDifference::from(found);

        let has_other_names = self.bindings.names.in_words(self.tabs.names())
            != version.bindings.names.in_words(version.tabs.names());
        let has_same_pivots =
            PivotRegistry::defines_the_same(self.pivots.as_deref(), version.pivots.as_deref());
        let has_other_model = self.relationships != version.relationships
            || self.stored_tables != version.stored_tables;
        let others = [
            (
                has_other_names,
                NotRestored::Object(ObjectType::DefinedName),
            ),
            (!has_same_pivots, NotRestored::Object(ObjectType::Pivot)),
            (has_other_model, NotRestored::DataModel),
            (
                self.styles.plain() != version.styles.plain(),
                NotRestored::PlainStyle,
            ),
            (
                self.circular.limits() != version.circular.limits(),
                NotRestored::CalculationSettings,
            ),
        ];
        for (is_different, kind) in others {
            if is_different {
                difference.add(kind);
            }
        }
        difference
    }
}
