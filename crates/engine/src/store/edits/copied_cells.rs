//! What a copy of cells takes along, and what a paste makes of the formats.

use sheetwrite_document::{
    CopiedCells, CopiedStyles, SheetArea, SheetId, Style, StyleId, StyleRuns,
};

use super::held_cells::cells_of;
use super::typing::columns_of;
use crate::store::cell_look::Look;
use crate::store::CellStore;

impl CellStore {
    pub(super) fn copied_cells(
        &mut self,
        cells: &SheetArea,
        is_values: bool,
    ) -> Option<CopiedCells> {
        let sheet = self.tabs.with_id(&cells.sheet_id)?;
        let area = cells.area;
        let content = self.copied_content(sheet, area, is_values).ok()?;

        let mut shown = Vec::new();
        for column in columns_of(area) {
            for alike in self.looks(cells, column) {
                let number = Some(alike.look.shown().number());
                shown.extend(cells_of(alike.area).map(|_| number));
            }
        }
        let styles = StyleRuns::new(area, shown)?;
        let column_styles = columns_of(area)
            .map(|column| self.style_of_column(&cells.sheet_id, column).number())
            .collect();
        Some(CopiedCells {
            content,
            styles,
            column_styles,
        })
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
        let mut looks = Vec::new();
        for column in columns_of(cells.area) {
            for alike in self.looks(&cells, column) {
                looks.extend(cells_of(alike.area).map(|_| alike.look));
            }
        }

        // Cells below each other mostly show one style and get one.
        let mut last = None;
        let mut after = Vec::with_capacity(looks.len());
        for cell in looks.into_iter().zip(pasted.styles()) {
            let style = match (last, cell) {
                (Some((known, style)), _) if known == cell => style,
                (_, (_, None)) => None,
                (_, (look, Some(number))) => {
                    let new = StyleId::from_number(number);
                    let style = self.pasted_style(new, look, parts, keeps_locks)?;
                    let is_there = style == look.own || style == look.shown();
                    (!is_there).then(|| style.number())
                }
            };
            last = Some((cell, style));
            after.push(style);
        }

        StyleRuns::new(pasted.area(), after)
    }

    /// Only a cell whose lock differs from that beneath it needs a format.
    pub(super) fn styles_when_emptied(&mut self, cells: &SheetArea) -> Option<StyleRuns> {
        let mut after = Vec::new();
        for column in columns_of(cells.area) {
            for alike in self.looks(cells, column) {
                let (none, whole) = (StyleId::NOT_LISTED, CopiedStyles::Whole);
                let style = self.pasted_style(none, alike.look, whole, true)?;
                let needed = (style != none).then(|| style.number());
                after.extend(cells_of(alike.area).map(|_| needed));
            }
        }

        StyleRuns::new(cells.area, after)
    }

    /// `None` for a number that this workbook hasn't given.
    fn pasted_style(
        &mut self,
        new: StyleId,
        look: Look,
        parts: CopiedStyles,
        keeps_locks: bool,
    ) -> Option<StyleId> {
        // To keep its lock, a cell can need a format where none is pasted.
        let shown = look.shown();
        let is_unlisted = new == StyleId::NOT_LISTED;
        let keeps_all = !keeps_locks
            || (is_unlisted && self.is_locked_by(look.beneath) == self.is_locked_by(shown));
        if parts == CopiedStyles::Whole && keeps_all {
            return Some(new);
        }

        let source = if is_unlisted { look.beneath } else { new };
        let mut style = self.styles.get(source)?.clone();
        let cell = self.styles.get(shown)?.clone();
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
        Some(self.styles.add(style))
    }
}
