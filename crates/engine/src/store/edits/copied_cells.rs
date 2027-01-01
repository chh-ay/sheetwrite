//! What a copy of cells takes along, and what a paste makes of the formats.

use rustc_hash::FxHashMap;
use sheetwrite_document::{
    ChangeRefusal, CopiedCells, CopiedStyles, SheetArea, SheetId, Style, StyleId, StyleRun,
    StyleRuns,
};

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

        let shown = self.shown_styles(cells).into_iter();
        let counts = shown.map(|(cell_count, style)| (cell_count, Some(style.number())));
        let styles = StyleRuns::from_counts(area, counts)
            .ok_or(ChangeRefusal::Fault("the styles of a copy"))?;
        let column_styles = columns_of(area)
            .map(|column| self.style_of_column(sheet_id, column).number())
            .collect();
        Ok(CopiedCells {
            content,
            styles,
            column_styles,
        })
    }

    /// How many cells show a style, down one column after the other.
    fn shown_styles(&mut self, cells: &SheetArea) -> Vec<(u64, StyleId)> {
        let mut shown = Vec::new();
        for column in columns_of(cells.area) {
            let looks = self.looks(cells, column).into_iter();
            shown.extend(looks.map(|alike| (alike.cell_count(), alike.look.shown)));
        }
        shown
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
        let shown_styles = self.shown_styles(&cells);

        let mut known: FxHashMap<(StyleId, u32), StyleId> = FxHashMap::default();
        let mut style_after = |shown: StyleId, number: u32| -> Option<StyleId> {
            if let Some(&style) = known.get(&(shown, number)) {
                return Some(style);
            }
            let new = StyleId::from_number(number);
            let style = self.pasted_style(new, shown, parts, keeps_locks)?;
            known.insert((shown, number), style);
            Some(style)
        };
        // An unknown number ends the runs too early.
        let after =
            overlaps(shown_styles, pasted.runs()).map_while(|(cell_count, shown, given)| {
                let Some(number) = given else {
                    return Some((cell_count, None));
                };
                let style = style_after(shown, number)?;
                Some((cell_count, (style != shown).then(|| style.number())))
            });
        StyleRuns::from_counts(pasted.area(), after)
            .ok_or(ChangeRefusal::Fault("the styles after a paste"))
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

/// So many cells that show one style and are given one. Both lists are about the same cells.
fn overlaps(
    shown: Vec<(u64, StyleId)>,
    given: &[StyleRun],
) -> impl Iterator<Item = (u64, StyleId, Option<u32>)> + '_ {
    let mut shown = shown.into_iter();
    let mut given = given.iter().copied();
    let mut next = (shown.next(), given.next());
    std::iter::from_fn(move || {
        let (Some(own), Some(run)) = (&mut next.0, &mut next.1) else {
            return None;
        };
        let cell_count = own.0.min(run.cell_count);
        let both = (cell_count, own.1, run.style);
        own.0 -= cell_count;
        run.cell_count -= cell_count;

        if own.0 == 0 {
            next.0 = shown.next();
        }
        if next.1.is_some_and(|rest| rest.cell_count == 0) {
            next.1 = given.next();
        }
        Some(both)
    })
}
