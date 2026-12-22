//! The number formats and locales of a Find session: the text a formatted
//! number shows, which Find compares in place of the number's own text. The
//! host passes them for each searched sheet ([`CellStore::find_texts_formats`])
//! before a search, in the style ids the cells carry and each column's own
//! format and locale, and again when any of them changes.

use super::*;
use crate::eval::number_locale::{formula_bar_shows, NumberLocale, NumberLocales};
use std::cell::RefCell;

/// Months and days a locale names.
const MONTHS: usize = 12;
const DAYS: usize = 7;
/// Strings per locale in the host's packed table: tag, decimal separator,
/// group separator, date separator, short date, long time, whether the
/// formula bar shows a whole date's time (`1`, or empty for not), then month
/// names, month abbreviations, day names and day abbreviations from Sunday.
const LOCALE_FIELDS: usize = 7 + 2 * MONTHS + 2 * DAYS;

thread_local! {
    /// The formats of each sheet of the Find session, which a workbook
    /// search reads in turn; none while the find bar is closed.
    static FIND_FORMATS: RefCell<Vec<FindFormats>> = const { RefCell::new(Vec::new()) };
    /// The tables passed so far, which numbers each table.
    static GENERATIONS: Cell<u64> = const { Cell::new(0) };
}

/// What a formatted number of the searched sheet shows, by its style id and
/// column.
pub(crate) struct FindFormats {
    /// The store's address, and the sheet.
    store: usize,
    sheet: SheetHandle,
    generation: u64,
    locales: NumberLocales,
    /// Each locale's tag, by locale index.
    tags: Vec<String>,
    /// The distinct format codes in use.
    codes: Vec<String>,
    /// The ASCII characters, folded to lower case, a number shown with each
    /// code can hold ([`code_alphabet`]); `None` for a code that can show
    /// any, such as a date's month names.
    alphabets: Vec<Option<u128>>,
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
pub(crate) struct FormatTable {
    pub(crate) locales: Vec<String>,
    pub(crate) codes: Vec<String>,
    pub(crate) style_codes: Vec<u32>,
    pub(crate) column_codes: Vec<u32>,
    pub(crate) column_tags: Vec<u32>,
    pub(crate) formulas: bool,
}

impl FindFormats {
    /// The formats of `sheet` of `store`, or `None` when an index points
    /// past its table or the locale table is not whole.
    pub(crate) fn new(store: &CellStore, sheet: SheetHandle, table: FormatTable) -> Option<Self> {
        let (rows, rest) = table.locales.as_chunks::<LOCALE_FIELDS>();
        if !rest.is_empty() {
            return None;
        }
        let in_table = |index: u32, length: usize| usize_from_u32(index) <= length;
        let tag_count = rows.len();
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
        // US English's separators, and each passed locale's decimal and group.
        let separators = rows
            .iter()
            .flat_map(|row| [&row[1], &row[2]])
            .fold(ascii_set(".,"), |set, text| set | ascii_set(text));
        let alphabets = codes
            .iter()
            .map(|code| code_alphabet(code, table.formulas).map(|set| set | separators))
            .collect();
        let tags = rows.iter().map(|row| row[0].clone()).collect();
        let locales = rows.iter().map(|row| (row[0].clone(), locale_of(row)));
        let shows: Vec<bool> = codes
            .iter()
            .map(|code| !is_general(code) && (!table.formulas || formula_bar_shows(code)))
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
            codes: table.codes,
            alphabets,
            shows,
            style_codes: table.style_codes,
            any_style_shows,
            column_codes: table.column_codes,
            column_tags: table.column_tags,
            formulas: table.formulas,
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

    /// Whether some cell style's own code shows a formatted text; without
    /// one, every cell of a column reads its column's code.
    pub(super) const fn any_style_shows(&self) -> bool {
        self.any_style_shows
    }

    /// Whether `column`'s own number format shows a formatted text.
    pub(super) fn column_shows(&self, column: usize) -> bool {
        self.column_codes
            .get(column)
            .is_some_and(|&index| self.index_shows(index))
    }

    /// Whether any cell of `column` can be compared by a formatted text: the
    /// column's own code shows one, or a style's does, which any cell can carry.
    pub(super) fn column_may_format(&self, column: usize) -> bool {
        self.any_style_shows || self.column_shows(column)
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
    /// false, and under Look in: Formulas for a date Excel cannot show, whose
    /// formula bar shows the number as stored: Find compares the number's own
    /// text (Excel's Find matches `-1`, never `#`, in such a cell).
    pub(crate) fn text(&self, number: f64, style_id: u32, column: usize) -> Option<FormattedText> {
        let index = self
            .code_index(style_id, column)
            .filter(|&index| self.index_shows(index))?;
        let code = self.codes[usize_from_u32(index - 1)].as_str();
        let tag = self
            .column_tags
            .get(column)
            .and_then(|&tag| tag.checked_sub(1))
            .map(|tag| self.tags[usize_from_u32(tag)].as_str());
        let text = find_text_family(&self.locales, number, code, tag, self.formulas)?;
        // A date Excel cannot show is written as one `#`, the cell's fill.
        Some(if text == "#" {
            FormattedText::Filled
        } else {
            FormattedText::Shown(text)
        })
    }

    /// The distinct format codes in use.
    pub(crate) fn codes(&self) -> &[String] {
        &self.codes
    }

    /// The code index plus one of a cell: its style's, else its column's.
    pub(crate) fn code_index(&self, style_id: u32, column: usize) -> Option<u32> {
        match self.style_codes.get(usize_from_u32(style_id)) {
            Some(&index) if index != 0 => Some(index),
            _ => self.column_codes.get(column).copied(),
        }
    }

    /// Whether the text a number shows in a cell of style `style_id` in
    /// `column` can't hold one of the characters in `chars`, an
    /// [`ascii_set`]: a query holding one can't match it.
    pub(super) fn rules_out(&self, style_id: u32, column: usize, chars: u128) -> bool {
        self.code_index(style_id, column)
            .and_then(|index| index.checked_sub(1))
            .and_then(|code| self.alphabets[usize_from_u32(code)])
            .is_some_and(|alphabet| chars & !alphabet != 0)
    }

    /// Whether the code at `index` plus one shows a formatted text; 0 is General.
    fn index_shows(&self, index: u32) -> bool {
        index
            .checked_sub(1)
            .is_some_and(|code| self.shows[usize_from_u32(code)])
    }
}

/// The ASCII characters of `text`, folded to lower case, one bit each.
pub(super) fn ascii_set(text: &str) -> u128 {
    text.bytes()
        .filter(u8::is_ascii)
        .fold(0, |set, byte| set | 1 << byte.to_ascii_lowercase())
}

/// The characters any number's text can hold besides its code's literals:
/// digits, signs, the exponent, the percent sign, a fraction's slash, the
/// parentheses and spaces of accounting codes.
const NUMBER_CHARACTERS: &str = "0123456789-+.,%/ ()e";

/// The ASCII characters (folded, [`ascii_set`]) a number shown with `code`
/// can hold, besides its locale's separators: under Look in: Values the
/// code's quoted, escaped and fill characters and its currency symbol too.
/// Colors, conditions and locale tags in brackets show nothing. `None` when the code can
/// show any: one with a date or time part, an elapsed time or another
/// letter token (`General`, `AM/PM`) besides the exponent's `E`.
fn code_alphabet(code: &str, formulas: bool) -> Option<u128> {
    let mut literals = String::new();
    let mut chars = code.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => literals.extend(chars.by_ref().take_while(|&next| next != '"')),
            '\\' | '*' => literals.extend(chars.next()),
            '_' => {
                chars.next();
            }
            '[' => {
                let inside: String = chars.by_ref().take_while(|&next| next != ']').collect();
                if !inside.is_empty()
                    && inside
                        .chars()
                        .all(|next| matches!(next.to_ascii_lowercase(), 'h' | 'm' | 's'))
                {
                    return None;
                }
                // A currency tag (`[$USD-409]`) shows its symbol.
                if let Some(currency) = inside.strip_prefix('$') {
                    literals.extend(currency.chars().take_while(|&next| next != '-'));
                }
            }
            'e' | 'E' => {}
            _ if ch.is_ascii_alphabetic() => return None,
            _ => literals.push(ch),
        }
    }
    let shown = if formulas { 0 } else { ascii_set(&literals) };
    Some(ascii_set(NUMBER_CHARACTERS) | shown)
}

/// Whether `code` is General, which shows a number as its own text.
const fn is_general(code: &str) -> bool {
    code.is_empty() || code.eq_ignore_ascii_case("general")
}

/// The text family's body of [`CellStore::find_texts_formats`]: reading
/// the locales and the codes, and replacing the sheet's table, is its code
/// too. Whether the table was whole and is set.
#[inline(never)]
fn find_formats_family(store: &CellStore, sheet: SheetHandle, table: FormatTable) -> bool {
    let Some(formats) = FindFormats::new(store, sheet, table) else {
        return false;
    };
    FIND_FORMATS.with_borrow_mut(|tables| {
        // One store searches at a time: another's tables are stale.
        tables.retain(|kept| kept.store == formats.store && kept.sheet != formats.sheet);
        tables.push(formats);
    });
    true
}

/// The text family's body of [`FindFormats::text`]: the number formatter is
/// the text family's code, so the primary module carries none of it. A
/// table is set only while the text family is resident.
#[inline(never)]
fn find_text_family(
    locales: &NumberLocales,
    number: f64,
    code: &str,
    tag: Option<&str>,
    formulas: bool,
) -> Option<String> {
    if formulas {
        locales.formula_bar_text(number, code, tag)
    } else {
        Some(locales.cell_text(number, Some(code), tag))
    }
}

/// A locale from its packed strings.
fn locale_of(row: &[String; LOCALE_FIELDS]) -> NumberLocale {
    const NAMES: usize = 7;
    let name = |at: usize| row[NAMES + at].clone();
    NumberLocale {
        decimal: row[1].clone(),
        group: row[2].clone(),
        date_separator: row[3].clone(),
        short_date: row[4].clone(),
        long_time: row[5].clone(),
        month_names: std::array::from_fn(name),
        month_abbreviations: std::array::from_fn(|month| name(MONTHS + month)),
        day_names: std::array::from_fn(|day| name(2 * MONTHS + day)),
        day_abbreviations: std::array::from_fn(|day| name(2 * MONTHS + DAYS + day)),
        whole_date_shows_time: !row[6].is_empty(),
    }
}

/// The text Find compares for a formatted number.
pub(crate) enum FormattedText {
    /// The text the cell (or under Look in: Formulas, the formula bar) shows.
    Shown(String),
    /// A date Excel cannot show, whose cell it fills with `#`: under Look in:
    /// Values Excel's Find matches it with a query of `#` only, as part of
    /// the cell.
    Filled,
}

/// Calls `read` with the formats of `sheet` of `store`, or `None` when the
/// host has passed none for them.
pub(super) fn with_find_formats<R>(
    store: &CellStore,
    sheet: SheetHandle,
    read: impl FnOnce(Option<&FindFormats>) -> R,
) -> R {
    let address = std::ptr::from_ref(store).addr();
    FIND_FORMATS.with_borrow(|tables| {
        read(
            tables
                .iter()
                .find(|table| table.store == address && table.sheet == sheet),
        )
    })
}

/// Drops the formats of every sheet, as the find bar closes.
pub(super) fn clear_find_formats() {
    let tables = FIND_FORMATS.take();
    // Tables are set only while the text family is resident, whose code
    // drops them.
    if !tables.is_empty() {
        find_formats_drop_family(tables);
    }
}

/// Drops `tables`: the text family's code, so the primary module carries
/// none of their drop glue.
#[inline(never)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "taking the tables by value is what drops them here"
)]
fn find_formats_drop_family(tables: Vec<FindFormats>) {
    _ = tables;
}

#[wasm_bindgen]
impl CellStore {
    /// Sets the number formats Find compares the formatted numbers of
    /// `sheet` by, replacing any others. `locales` packs each locale the
    /// columns use as `tag, decimal, group, dateSeparator, shortDate,
    /// longTime, wholeDateShowsTime` (`1`, or empty when the formula bar shows
    /// a whole date alone), then its 12 month names, 12 month abbreviations, 7 day names
    /// and 7 day abbreviations from Sunday. `styleCodes[styleId]` is the
    /// index into `codes` plus one of the style's number format, 0 for none;
    /// `columnCodes[column]` the same for the column's own format, 0 for
    /// General; `columnTags[column]` the index of its locale plus one, 0 for
    /// US English. With `formulas`, a number is compared by the formula bar's
    /// text. Returns `false`, changing nothing, for a malformed table, and
    /// for one with a format while the text family, whose code formats, is
    /// not resident: the call asks for it, and the host sends the table again
    /// once it arrives.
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
        // A table of General alone formats nothing: with no table set, none
        // is kept or dropped, and the text family isn't needed.
        let formats_any = table.codes.iter().any(|code| !is_general(code));
        if !formats_any && FIND_FORMATS.with_borrow(Vec::is_empty) {
            return true;
        }
        // The formatter and the table are the text family's code: a table
        // with a format waits for it. A table is set only while it is
        // resident.
        #[cfg(feature = "analysis")]
        if formats_any && !crate::families::is_resident(crate::families::Module::Text) {
            return false;
        }
        find_formats_family(self, SheetHandle::from_raw(sheet), table)
    }
}

#[cfg(test)]
#[path = "formats_tests.rs"]
mod tests;
