//! The number formats and locales of a Find session: the text a formatted
//! number shows, which Find compares in place of the number's own text. The
//! host passes them for the searched sheet ([`CellStore::find_texts_formats`])
//! before a search, in the style ids the cells carry and each column's own
//! format and locale, and again when any of them changes.
#![cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the scan compares formatted numbers by these texts"
    )
)]

use super::*;
use crate::eval::number_locale::{formula_bar_shows, NumberLocale, NumberLocales};
use std::cell::RefCell;

/// Months and days a locale names.
const MONTHS: usize = 12;
const DAYS: usize = 7;
/// Strings per locale in the host's packed table: tag, decimal separator,
/// group separator, date separator, short date, long time, then month
/// names, month abbreviations, day names and day abbreviations from Sunday.
const LOCALE_FIELDS: usize = 6 + 2 * MONTHS + 2 * DAYS;

thread_local! {
    /// The formats of the Find session; none while the find bar is closed.
    static FIND_FORMATS: RefCell<Option<FindFormats>> = const { RefCell::new(None) };
    /// The tables passed so far, which numbers each table.
    static GENERATIONS: Cell<u64> = const { Cell::new(0) };
}

/// What a formatted number of the searched sheet shows, by its style id and
/// column.
pub(super) struct FindFormats {
    /// The store's address, and the sheet.
    store: usize,
    sheet: SheetHandle,
    generation: u64,
    locales: NumberLocales,
    /// Each locale's tag, by locale index.
    tags: Vec<String>,
    /// The distinct format codes in use.
    codes: Vec<String>,
    /// Whether a number with each code is compared by a formatted text:
    /// any code but General, and under Look in: Formulas only a code the
    /// formula bar writes (a date, a time or a percentage).
    shows: Vec<bool>,
    /// A style's code index plus one, by style id; 0 for a style without a
    /// number format, whose cells take their column's.
    style_codes: Vec<u32>,
    /// Whether any style's code shows a formatted text.
    any_style_shows: bool,
    /// A column's own code index plus one; 0 for General.
    column_codes: Vec<u32>,
    /// A column's locale index plus one; 0 for US English.
    column_tags: Vec<u32>,
    /// Look in: Formulas, which compares the formula bar's text.
    formulas: bool,
}

/// The table the host passes for one sheet.
struct FormatTable {
    locales: Vec<String>,
    codes: Vec<String>,
    style_codes: Vec<u32>,
    column_codes: Vec<u32>,
    column_tags: Vec<u32>,
    formulas: bool,
}

impl FindFormats {
    /// The formats of `sheet` of `store`, or `None` when an index points
    /// past its table or the locale table is not whole.
    fn new(store: &CellStore, sheet: SheetHandle, table: FormatTable) -> Option<Self> {
        let rows = table.locales.chunks_exact(LOCALE_FIELDS);
        if !rows.remainder().is_empty() {
            return None;
        }
        let in_table = |index: u32, length: usize| usize_from_u32(index) <= length;
        let tag_count = table.locales.len() / LOCALE_FIELDS;
        let codes = &table.codes;
        if !table
            .style_codes
            .iter()
            .chain(&table.column_codes)
            .all(|&index| in_table(index, codes.len()))
            || !table
                .column_tags
                .iter()
                .all(|&index| in_table(index, tag_count))
        {
            return None;
        }
        let mut tags = Vec::with_capacity(tag_count);
        let mut locales = Vec::with_capacity(tag_count);
        for row in rows {
            tags.push(row[0].clone());
            locales.push((row[0].clone(), locale_of(&row[1..])?));
        }
        let shows: Vec<bool> = codes
            .iter()
            .map(|code| {
                !code.is_empty()
                    && !code.eq_ignore_ascii_case("general")
                    && (!table.formulas || formula_bar_shows(code))
            })
            .collect();
        let code_shows = |index: u32| {
            index
                .checked_sub(1)
                .is_some_and(|code| shows[usize_from_u32(code)])
        };
        let any_style_shows = table.style_codes.iter().any(|&index| code_shows(index));
        let generation = GENERATIONS.get() + 1;
        GENERATIONS.set(generation);
        Some(Self {
            store: std::ptr::from_ref(store).addr(),
            sheet,
            generation,
            locales: NumberLocales::new(locales),
            tags,
            shows,
            style_codes: table.style_codes,
            any_style_shows,
            column_codes: table.column_codes,
            column_tags: table.column_tags,
            formulas: table.formulas,
            codes: table.codes,
        })
    }

    /// Numbers the table: every [`CellStore::find_texts_formats`] call gives
    /// a new one, so texts kept from an earlier table can tell they are stale.
    pub(super) const fn generation(&self) -> u64 {
        self.generation
    }

    /// Look in: Formulas, where a formatted number is compared by the
    /// formula bar's text.
    pub(super) const fn look_in_formulas(&self) -> bool {
        self.formulas
    }

    /// Whether any cell of `column` can be compared by a formatted text: the
    /// column's own code shows one, or a style's does, which any cell can carry.
    pub(super) fn column_may_format(&self, column: usize) -> bool {
        self.any_style_shows
            || self
                .column_codes
                .get(column)
                .is_some_and(|&index| self.index_shows(index))
    }

    /// Whether a number in a cell of style `style_id` in `column` is compared
    /// by a formatted text, which [`Self::text`] writes.
    pub(super) fn formatted(&self, style_id: u32, column: usize) -> bool {
        self.code_index(style_id, column)
            .is_some_and(|index| self.index_shows(index))
    }

    /// The text Find compares for `number` in a cell of style `style_id` in
    /// `column`: what the cell shows under Look in: Values, what the formula
    /// bar shows under Look in: Formulas. `None` when [`Self::formatted`] is
    /// false: Find compares the number's own text.
    pub(super) fn text(&self, number: f64, style_id: u32, column: usize) -> Option<String> {
        let index = self
            .code_index(style_id, column)
            .filter(|&index| self.index_shows(index))?;
        let code = self.codes[usize_from_u32(index - 1)].as_str();
        let tag = self
            .column_tags
            .get(column)
            .and_then(|&tag| tag.checked_sub(1))
            .map(|tag| self.tags[usize_from_u32(tag)].as_str());
        if self.formulas {
            self.locales.formula_bar_text(number, code, tag)
        } else {
            Some(self.locales.cell_text(number, Some(code), tag))
        }
    }

    /// The code index plus one of a cell: its style's, else its column's.
    fn code_index(&self, style_id: u32, column: usize) -> Option<u32> {
        match self.style_codes.get(usize_from_u32(style_id)) {
            Some(&index) if index != 0 => Some(index),
            _ => self.column_codes.get(column).copied(),
        }
    }

    /// Whether the code at `index` plus one shows a formatted text; 0 is General.
    fn index_shows(&self, index: u32) -> bool {
        index
            .checked_sub(1)
            .is_some_and(|code| self.shows[usize_from_u32(code)])
    }
}

/// A locale from its packed strings after the tag.
fn locale_of(fields: &[String]) -> Option<NumberLocale> {
    let names = |from: usize, count: usize| fields.get(from..from + count).map(<[String]>::to_vec);
    Some(NumberLocale {
        decimal: fields[0].clone(),
        group: fields[1].clone(),
        date_separator: fields[2].clone(),
        short_date: fields[3].clone(),
        long_time: fields[4].clone(),
        month_names: names(5, MONTHS)?.try_into().ok()?,
        month_abbreviations: names(5 + MONTHS, MONTHS)?.try_into().ok()?,
        day_names: names(5 + 2 * MONTHS, DAYS)?.try_into().ok()?,
        day_abbreviations: names(5 + 2 * MONTHS + DAYS, DAYS)?.try_into().ok()?,
    })
}

/// Calls `read` with the formats of `sheet` of `store`, or `None` when the
/// host has passed none for them.
pub(super) fn with_find_formats<R>(
    store: &CellStore,
    sheet: SheetHandle,
    read: impl FnOnce(Option<&FindFormats>) -> R,
) -> R {
    FIND_FORMATS.with_borrow(|formats| {
        read(formats.as_ref().filter(|formats| {
            formats.store == std::ptr::from_ref(store).addr() && formats.sheet == sheet
        }))
    })
}

/// Drops the formats, as the find bar closes.
pub(super) fn clear_find_formats() {
    FIND_FORMATS.set(None);
}

#[wasm_bindgen]
impl CellStore {
    /// Sets the number formats Find compares the formatted numbers of
    /// `sheet` by, replacing any others. `locales` packs each locale the
    /// columns use as `tag, decimal, group, dateSeparator, shortDate,
    /// longTime`, then its 12 month names, 12 month abbreviations, 7 day names
    /// and 7 day abbreviations from Sunday. `styleCodes[styleId]` is the
    /// index into `codes` plus one of the style's number format, 0 for none;
    /// `columnCodes[column]` the same for the column's own format, 0 for
    /// General; `columnTags[column]` the index of its locale plus one, 0 for
    /// US English. With `formulas`, a number is compared by the formula bar's
    /// text. Returns `false`, changing nothing, for a malformed table.
    #[wasm_bindgen(js_name = findTextsFormats)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the sheet, the tables and the Look in flag as plain arguments, without building an object"
    )]
    pub fn find_texts_formats(
        &self,
        sheet: u32,
        locales: Vec<String>,
        codes: Vec<String>,
        style_codes: Vec<u32>,
        column_codes: Vec<u32>,
        column_tags: Vec<u32>,
        formulas: bool,
    ) -> bool {
        let table = FormatTable {
            locales,
            codes,
            style_codes,
            column_codes,
            column_tags,
            formulas,
        };
        let Some(formats) = FindFormats::new(self, SheetHandle::from_raw(sheet), table) else {
            return false;
        };
        FIND_FORMATS.set(Some(formats));
        true
    }
}

#[cfg(test)]
#[path = "formats_tests.rs"]
mod tests;
