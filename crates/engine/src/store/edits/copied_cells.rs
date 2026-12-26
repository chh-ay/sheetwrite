//! What a copy of cells takes along, and what a paste makes of the formats.

use sheetwrite_document::address::SheetArea;
use sheetwrite_document::document::SheetId;
use sheetwrite_document::edit::ChangeRefusal;
use sheetwrite_document::edit::CopiedCells;
use sheetwrite_document::edit::CopiedStyles;
use sheetwrite_document::style::Style;
use sheetwrite_document::style::StyleId;
use sheetwrite_document::style::StyleRuns;

use super::held_cells::cells_of;
use super::typing::columns_of;
use crate::store::CellStore;

impl CellStore {
    pub(super) fn copied_cells(
        &mut self,
        cells: &SheetArea,
        is_values: bool,
    ) -> Result<CopiedCells, ChangeRefusal> {
        let sheet_id = &cells.sheet_id;
        let sheet = self
            .tabs
            .with_id(sheet_id)
            .ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))?;
        let area = cells.area;
        let content = self.copied_content(sheet, area, is_values)?;

        let mut shown = Vec::new();
        for column in columns_of(area) {
            for alike in self.looks(cells, column) {
                let number = Some(alike.look.shown.number());
                shown.extend(cells_of(alike.area).map(|_| number));
            }
        }
        let styles =
            StyleRuns::new(area, shown).ok_or(ChangeRefusal::Fault("the styles of a copy"))?;
        let column_styles = columns_of(area)
            .map(|column| self.style_of_column(sheet_id, column).number())
            .collect();
        Ok(CopiedCells {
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
    ) -> Result<StyleRuns, ChangeRefusal> {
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
        let mut after = Vec::with_capacity(shown_styles.len());
        for cell in shown_styles.into_iter().zip(pasted.styles()) {
            let style = match (last, cell) {
                (Some((known, style)), _) if known == cell => style,
                (_, (_, None)) => None,
                (_, (shown, Some(number))) => {
                    let new = StyleId::from_number(number);
                    let style = self
                        .pasted_style(new, shown, parts, keeps_locks)
                        .ok_or(ChangeRefusal::Fault("the number of a pasted style"))?;
                    (style != shown).then(|| style.number())
                }
            };
            last = Some((cell, style));
            after.push(style);
        }

        StyleRuns::new(pasted.area(), after).ok_or(ChangeRefusal::Fault("the styles after a paste"))
    }

    /// `None` for a number that this workbook hasn't given.
    fn pasted_style(
        &mut self,
        new: StyleId,
        shown: StyleId,
        parts: CopiedStyles,
        keeps_locks: bool,
    ) -> Option<StyleId> {
        if parts == CopiedStyles::Whole && !keeps_locks {
            return Some(new);
        }

        let mut style = self.styles.get(new)?.clone();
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
