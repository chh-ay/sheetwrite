//! What a typed text and a new format make of cells, by what each of them shows.

use std::borrow::Cow;
use std::iter::repeat_n;

use rustc_hash::FxHashMap;
use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, Col};
use sheetwrite_document::{
    CellInput, ChangeRefusal, FormatCode, NoTyping, NumberFormat, SheetArea, Style, StyleId,
    StyleRuns, TypedCells,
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
        let mut typed = Vec::new();
        for column in columns_of(cells.area) {
            let locale = self.number_locale(cells, column);
            let mut known: FxHashMap<_, Option<TypedCells>> = FxHashMap::default();

            for alike in self.looks(cells, column) {
                let first = known
                    .entry((alike.look.shown, alike.look.is_header))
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
        let (mut input, entry_code) = read_typing(text, shown_code, locale)?;
        // The header of a table column keeps what the person sees while typing.
        if cells.look.is_header && matches!(input, CellInput::Number(_)) {
            input = CellInput::Text(Cow::Owned(text.trim().to_owned()));
        }

        let entry_format =
            FormatCode::new(&entry_code).filter(|_| shown_code.is_none() && !cells.look.is_header);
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
    ) -> Result<StyleRuns, ChangeRefusal> {
        let mut known: FxHashMap<StyleId, StyleId> = FxHashMap::default();
        let mut after = Vec::new();
        for column in columns_of(cells.area) {
            for AlikeCells { area, look } in self.looks(cells, column) {
                let entry = known.entry(look.shown);
                let style = *entry.or_insert_with(|| match change {
                    Some(laid_over) => self.styles.changed(look.shown, laid_over),
                    None => StyleId::NOT_LISTED,
                });
                let changed = (style != look.own).then_some(style.number());
                after.extend(repeat_n(
                    changed,
                    usize_from_u32(area.lines(Axis::Row).count()),
                ));
            }
        }

        StyleRuns::new(cells.area, after)
            .ok_or(ChangeRefusal::Fault("the styles after a change of them"))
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
