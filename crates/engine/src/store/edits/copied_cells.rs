//! What a copy of cells takes along, and what a paste makes of the formats.

use sheetwrite_base::Area;
use sheetwrite_document::{CopiedCells, SheetArea, SheetId, StyleId, StyleRuns};

use super::held_cells::cells_of;
use super::typing::columns_of;
use super::undo_record::cell_at;
use crate::store::CellStore;

impl CellStore {
    pub(super) fn copied_cells(
        &mut self,
        cells: &SheetArea,
        is_values: bool,
    ) -> Option<CopiedCells> {
        let sheet = self.tabs.with_id(&cells.sheet_id)?;
        let area = cells.area;
        let cut_spills: Vec<Area> = self
            .spills_over(sheet, area)
            .filter(|spill| !area.contains(spill.first()))
            .collect();
        let is_value = |(row, column)| {
            let is_in = |spill: &Area| cell_at(row, column).is_some_and(|at| spill.contains(at));
            is_values || cut_spills.iter().any(is_in)
        };
        let content = self.copied_content(sheet, area, is_value).ok()?;

        let mut shown = Vec::new();
        for column in columns_of(area) {
            for alike in self.looks(cells, column) {
                let number = Some(alike.look.shown.number());
                shown.extend(cells_of(alike.area).map(|_| number));
            }
        }
        let styles = StyleRuns::new(area, shown)?;
        Some(CopiedCells { content, styles })
    }

    /// A cell that shows the style already keeps its own, or none.
    pub(super) fn styles_after_paste(
        &mut self,
        sheet_id: &SheetId,
        pasted: &StyleRuns,
        keeps_locks: bool,
    ) -> Option<StyleRuns> {
        let cells = SheetArea {
            sheet_id: sheet_id.clone(),
            area: pasted.area(),
        };
        let mut wanted = pasted.styles();
        let mut after = Vec::new();
        for column in columns_of(cells.area) {
            for alike in self.looks(&cells, column) {
                for _ in cells_of(alike.area) {
                    let new = StyleId::from_number(wanted.next()??);
                    let style = if keeps_locks {
                        self.with_lock_of(new, alike.look.shown)
                    } else {
                        new
                    };
                    after.push((style != alike.look.shown).then_some(style.number()));
                }
            }
        }

        StyleRuns::new(cells.area, after)
    }

    fn with_lock_of(&mut self, style: StyleId, cell: StyleId) -> StyleId {
        let lock_in = |id| self.styles.get(id).and_then(|own| own.protection.locked);
        let locked = lock_in(cell);
        if lock_in(style) == locked {
            return style;
        }

        let mut own = self.styles.get(style).cloned().unwrap_or_default();
        own.protection.locked = locked;
        self.styles.add(own)
    }
}
