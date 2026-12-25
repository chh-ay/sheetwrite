//! What a copy of cells takes along, and what a paste makes of the formats.

use sheetwrite_base::Area;
use sheetwrite_document::{
    CopiedCells, CopiedStyles, SheetArea, SheetId, Style, StyleId, StyleRuns,
};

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
        parts: CopiedStyles,
        keeps_locks: bool,
    ) -> Option<StyleRuns> {
        let cells = SheetArea {
            sheet_id: sheet_id.clone(),
            area: pasted.area(),
        };
        let mut shown_styles = Vec::new();
        for column in columns_of(cells.area) {
            for alike in self.looks(&cells, column) {
                shown_styles.extend(cells_of(alike.area).map(|_| alike.look.shown));
            }
        }

        // Cells below each other mostly show one style and get one.
        let mut last = None;
        let cells_and_new = shown_styles.into_iter().zip(pasted.styles());
        let after = cells_and_new.map(|cell| match last {
            Some((known, style)) if known == cell => style,
            _ => {
                let (shown, new) = cell;
                let style = new
                    .map(|number| {
                        self.pasted_style(StyleId::from_number(number), shown, parts, keeps_locks)
                    })
                    .filter(|style| *style != shown)
                    .map(StyleId::number);
                last = Some((cell, style));
                style
            }
        });

        StyleRuns::new(pasted.area(), after)
    }

    fn pasted_style(
        &mut self,
        new: StyleId,
        shown: StyleId,
        parts: CopiedStyles,
        keeps_locks: bool,
    ) -> StyleId {
        if parts == CopiedStyles::Whole && !keeps_locks {
            return new;
        }

        let style_of = |id| self.styles.get(id).unwrap_or_else(|| self.styles.plain());
        let (mut style, cell) = (style_of(new).clone(), style_of(shown).clone());
        let locked = cell.protection.locked;
        match parts {
            CopiedStyles::Whole => {}
            CopiedStyles::WithoutBorders => style.borders = cell.borders,
            CopiedStyles::OnlyNumberFormats => {
                style = Style {
                    number_format: style.number_format,
                    ..cell
                };
            }
        }
        if keeps_locks {
            style.protection.locked = locked;
        }
        self.styles.add(style)
    }
}
