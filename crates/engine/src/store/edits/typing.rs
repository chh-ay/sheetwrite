//! What a typed text and a new format make of cells, by what each of them shows.

use std::iter::repeat_n;

use rustc_hash::FxHashMap;
use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, Col};
use sheetwrite_document::{
    FormatCode, NoTyping, NumberFormat, SheetArea, Style, StyleId, StyleRuns, TypedCells,
};

use crate::eval::text_entry::TypedInput;
use crate::store::cell_look::AlikeCells;
use crate::store::CellStore;

/// Reads a typed text for a cell with a number format, `None` for General, in a number locale.
/// The answer is `None` when nobody knows the locale.
pub(crate) type ReadTyping<'r> = dyn Fn(&str, Option<&str>, &str) -> Option<TypedInput> + 'r;

impl CellStore {
    pub(super) fn typed_cells(
        &mut self,
        cells: &SheetArea,
        text: &str,
        read_typing: &ReadTyping<'_>,
    ) -> Result<Vec<TypedCells>, NoTyping> {
        let of_rows = self.styles_of_rows(&cells.sheet_id, cells.area.lines(Axis::Row));
        let mut typed = Vec::new();
        for column in columns_of(cells.area) {
            let locale = self.number_locale(cells, column);
            let mut known: FxHashMap<StyleId, Option<TypedCells>> = FxHashMap::default();

            for alike in self.looks(cells, column, &of_rows) {
                let first = known
                    .entry(alike.look.shown)
                    .or_insert_with(|| self.typed_into(&alike, text, &locale, read_typing))
                    .as_ref()
                    .ok_or_else(|| NoTyping::UnknownLocale(locale.clone()))?;
                typed.push(TypedCells {
                    area: alike.area,
                    ..first.clone()
                });
            }
        }

        Ok(typed)
    }

    /// The entry brings its format only to a cell that shows General.
    fn typed_into(
        &mut self,
        cells: &AlikeCells,
        text: &str,
        locale: &str,
        read_typing: &ReadTyping<'_>,
    ) -> Option<TypedCells> {
        let shown = cells.look.shown;
        let style = self
            .styles
            .get(shown)
            .unwrap_or_else(|| self.styles.plain());
        let format = style.number_format.as_ref();
        let shown_code = format.and_then(NumberFormat::shown_code);
        let (input, entry_code) = read_typing(text, shown_code, locale)?;

        let entry_format = FormatCode::new(&entry_code).filter(|_| shown_code.is_none());
        let after = entry_format.map(|code| {
            let change = Style {
                number_format: Some(NumberFormat::Code(code)),
                ..Style::default()
            };
            self.styles.changed(shown, &change).number()
        });
        Some(TypedCells {
            area: cells.area,
            input,
            style: after,
        })
    }

    pub(super) fn styles_after(
        &mut self,
        cells: &SheetArea,
        change: Option<&Style>,
    ) -> Option<StyleRuns> {
        let of_rows = self.styles_of_rows(&cells.sheet_id, cells.area.lines(Axis::Row));
        let mut known: FxHashMap<StyleId, StyleId> = FxHashMap::default();
        let mut after = Vec::new();
        for column in columns_of(cells.area) {
            for AlikeCells { area, look } in self.looks(cells, column, &of_rows) {
                let style = match change {
                    Some(laid_over) => {
                        let entry = known.entry(look.shown);
                        *entry.or_insert_with(|| self.styles.changed(look.shown, laid_over))
                    }
                    None if look.of_line == StyleId::PLAIN => StyleId::NOT_LISTED,
                    // The format of the row or column would come back.
                    None => StyleId::PLAIN,
                };
                let changed = (style != look.own).then_some(style.number());
                after.extend(repeat_n(
                    changed,
                    usize_from_u32(area.lines(Axis::Row).count()),
                ));
            }
        }

        StyleRuns::new(cells.area, after)
    }

    fn number_locale(&self, cells: &SheetArea, column: Col) -> String {
        let settings = self.objects.document().settings(&cells.sheet_id);
        settings
            .and_then(|own| own.columns.get(column.index()))
            .and_then(|own| own.number_locale.clone())
            .unwrap_or_default()
    }
}

pub(super) fn columns_of(area: Area) -> impl Iterator<Item = Col> {
    (area.first().col.index()..=area.last().col.index()).filter_map(Col::new)
}
