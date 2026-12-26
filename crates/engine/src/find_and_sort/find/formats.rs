//! The number formats and locales of a Find session: Find compares the text a formatted number
//! shows in place of the number's own. The host passes them for each searched sheet
//! ([`FindSession::set_formats`]) before a search, and again when any of them changes.

use std::cell::Cell;

use super::*;
use crate::number_text::number_locale::formula_bar_shows;
use crate::number_text::number_locale::NumberLocale;
use crate::number_text::number_locale::NumberLocales;

thread_local! {
    /// The count of tables passed so far numbers each table.
    static GENERATIONS: Cell<u64> = const { Cell::new(0) };
}

pub(crate) struct FindFormats {
    sheet: SheetHandle,
    generation: u64,
    /// Those that `column_tags` counts from 1.
    locales: Vec<NumberLocale>,
    codes: Vec<String>,
    /// These are the ASCII characters, folded to lower case, a number shown with each code can hold
    /// ([`code_alphabet`]). It is `None` for a code that can show any, such as a date's month
    /// names.
    alphabets: Vec<Option<u128>>,
    /// A number is compared by a formatted text with any code but General, and under Look in:
    /// Formulas only with a code the formula bar writes (a date, a time or a percentage).
    shows: Vec<bool>,
    /// This is a code index plus one, by style id. It is 0 for a style without a number format,
    /// whose cells take their column's.
    style_codes: Vec<u32>,
    any_style_shows: bool,
    /// This is a code index plus one, and 0 for General.
    column_codes: Vec<u32>,
    /// This is a locale index plus one, and 0 for US English.
    column_tags: Vec<u32>,
    /// Look in: Formulas compares the formula bar's text.
    formulas: bool,
}

#[derive(Clone, Debug)]
pub struct FormatTable {
    /// The locales Excel's own words aren't known for, packed.
    pub locales: Vec<String>,
    /// The tags of the columns' locales, which `column_tags` counts from 1.
    pub tags: Vec<String>,
    pub codes: Vec<String>,
    pub style_codes: Vec<u32>,
    pub column_codes: Vec<u32>,
    pub column_tags: Vec<u32>,
    pub formulas: bool,
}

impl FindFormats {
    /// Returns `None` when an index points past its table, a tag has no locale, or the locale table
    /// is not whole.
    pub(crate) fn new(sheet: SheetHandle, table: FormatTable) -> Option<Self> {
        let known = NumberLocales::new(&table.locales)?;
        let tagged = table.tags.iter().map(|tag| known.get(tag).cloned());
        let locales = tagged.collect::<Option<Vec<_>>>()?;
        let in_table = |index: u32, length: usize| usize_from_u32(index) <= length;
        let tag_count = locales.len();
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
        // US English's separators come first, then those of each column's locale.
        let separators = locales.iter().fold(ascii_set(".,"), |set, locale| {
            set | ascii_set(&locale.decimal) | ascii_set(&locale.group)
        });
        let alphabets = codes
            .iter()
            .map(|code| code_alphabet(code, table.formulas).map(|set| set | separators))
            .collect();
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
            sheet,
            generation,
            locales,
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

    /// Every [`FindSession::set_formats`] call gives a new one, so texts kept from an earlier table
    /// can tell they are stale.
    pub(super) const fn generation(&self) -> u64 {
        self.generation
    }

    pub(super) const fn look_in_formulas(&self) -> bool {
        self.formulas
    }

    /// Without such a style, every cell of a column reads its column's code.
    pub(super) const fn any_style_shows(&self) -> bool {
        self.any_style_shows
    }

    pub(super) fn column_shows(&self, column: usize) -> bool {
        self.column_codes
            .get(column)
            .is_some_and(|&index| self.index_shows(index))
    }

    /// The column's own code shows a formatted text, or a style's does, which any cell can carry.
    pub(super) fn column_may_format(&self, column: usize) -> bool {
        self.any_style_shows || self.column_shows(column)
    }

    /// [`Self::text`] writes the formatted text.
    pub(super) fn formatted(&self, style_id: u32, column: usize) -> bool {
        self.code_index(style_id, column)
            .is_some_and(|index| self.index_shows(index))
    }

    /// This is what the cell shows under Look in: Values, and what the formula bar shows under Look
    /// in: Formulas. Returns `None` when [`Self::formatted`] is false, and under Look in: Formulas
    /// for a date Excel cannot show, whose formula bar shows the number as stored (Excel's Find
    /// matches `-1`, never `#`, in such a cell).
    pub(crate) fn text(&self, number: f64, style_id: u32, column: usize) -> Option<FormattedText> {
        let index = self
            .code_index(style_id, column)
            .filter(|&index| self.index_shows(index))?;
        let code = self.codes[usize_from_u32(index - 1)].as_str();
        let tag = self.column_tags.get(column).copied().unwrap_or_default();
        let locale = match tag.checked_sub(1) {
            Some(index) => &self.locales[usize_from_u32(index)],
            None => NumberLocale::us(),
        };
        let text = find_text_family(locale, number, code, self.formulas)?;
        // A date Excel cannot show is written as one `#`, the cell's fill.
        Some(if text == "#" {
            FormattedText::Filled
        } else {
            FormattedText::Shown(text)
        })
    }

    pub(crate) fn codes(&self) -> &[String] {
        &self.codes
    }

    /// This is the index plus one of the cell's style, else of its column.
    pub(crate) fn code_index(&self, style_id: u32, column: usize) -> Option<u32> {
        match self.style_codes.get(usize_from_u32(style_id)) {
            Some(&index) if index != 0 => Some(index),
            _ => self.column_codes.get(column).copied(),
        }
    }

    /// `chars` is an [`ascii_set`]. A query that holds a character the shown text can't hold can't
    /// match it.
    pub(super) fn rules_out(&self, style_id: u32, column: usize, chars: u128) -> bool {
        self.code_index(style_id, column)
            .and_then(|index| index.checked_sub(1))
            .and_then(|code| self.alphabets[usize_from_u32(code)])
            .is_some_and(|alphabet| chars & !alphabet != 0)
    }

    /// `index` is a code index plus one; 0 is General.
    fn index_shows(&self, index: u32) -> bool {
        index
            .checked_sub(1)
            .is_some_and(|code| self.shows[usize_from_u32(code)])
    }
}

/// Each ASCII character of `text`, folded to lower case, has one bit.
pub(super) fn ascii_set(text: &str) -> u128 {
    text.bytes()
        .filter(u8::is_ascii)
        .fold(0, |set, byte| set | 1 << byte.to_ascii_lowercase())
}

/// Any number's text can hold these besides its code's literals: digits, signs, the exponent, the
/// percent sign, a fraction's slash, the parentheses and spaces of accounting codes.
const NUMBER_CHARACTERS: &str = "0123456789-+.,%/ ()e";

/// The characters are folded ([`ascii_set`]) and leave out the locale's separators. Under Look in:
/// Values the code's quoted, escaped and fill characters and its currency symbol count too. Returns
/// `None` when the code can show any character: one with a date or time part, an elapsed time or
/// another letter token (`General`, `AM/PM`) besides the exponent's `E`.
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

const fn is_general(code: &str) -> bool {
    code.is_empty() || code.eq_ignore_ascii_case("general")
}

/// This is the text family's body of [`FindSession::set_formats`]. Returns whether the table was
/// whole and is set.
#[inline(never)]
fn find_formats_family(
    tables: &mut Vec<FindFormats>,
    sheet: SheetHandle,
    table: FormatTable,
) -> bool {
    let Some(formats) = FindFormats::new(sheet, table) else {
        return false;
    };

    tables.retain(|kept| kept.sheet != sheet);
    tables.push(formats);
    true
}

/// This is the text family's body of [`FindFormats::text`], so the primary module carries no number
/// formatter. A table is set only while the text family is resident.
#[inline(never)]
fn find_text_family(
    locale: &NumberLocale,
    number: f64,
    code: &str,
    formulas: bool,
) -> Option<String> {
    if formulas {
        locale.formula_bar_text(number, code)
    } else {
        Some(locale.cell_text(number, code))
    }
}

pub(crate) enum FormattedText {
    /// The cell shows this text, or under Look in: Formulas the formula bar.
    Shown(String),
    /// Excel fills the cell of a date it cannot show with `#`. Under Look in: Values its Find
    /// matches it with a query of `#` only, as part of the cell.
    Filled,
}

/// Returns `None` when the host has passed none.
pub(super) fn formats_of(tables: &[FindFormats], sheet: SheetHandle) -> Option<&FindFormats> {
    tables.iter().find(|table| table.sheet == sheet)
}

impl FindSession {
    #[expect(
        clippy::too_many_arguments,
        reason = "takes its JavaScript export's flat arguments"
    )]
    pub fn set_formats(
        &mut self,
        sheet: u32,
        locales: Vec<String>,
        tags: Vec<String>,
        codes: Vec<String>,
        style_codes: Vec<u32>,
        column_codes: Vec<u32>,
        column_tags: Vec<u32>,
        formulas: bool,
    ) -> bool {
        let table = FormatTable {
            locales,
            tags,
            codes,
            style_codes,
            column_codes,
            column_tags,
            formulas,
        };
        // A table of General alone formats nothing: none is kept, and the text family isn't needed.
        let formats_any = table.codes.iter().any(|code| !is_general(code));
        if !formats_any && self.formats.is_empty() {
            return true;
        }
        // The formatter and the table are the text family's code, so a table with a format waits
        // for it.
        if formats_any && !crate::host::families::is_resident(crate::host::families::Module::Text) {
            return false;
        }
        find_formats_family(&mut self.formats, SheetHandle::from_raw(sheet), table)
    }
}

#[cfg(test)]
mod tests;
