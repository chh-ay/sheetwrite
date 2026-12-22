//! The number formats and locales a sheet's cells are shown in. The host
//! passes them by style id and by column; the window and Find read a
//! number's text through them.

use crate::convert::usize_from_u32;
use crate::eval::number_format::section_color;
use crate::eval::number_locale::{NumberLocale, NumberLocales};

pub(crate) const MONTHS: usize = 12;
pub(crate) const DAYS: usize = 7;
/// Strings per locale in the host's packed table: tag, decimal separator,
/// group separator, date separator, short date, long time, whether the
/// formula bar shows a whole date's time (`1`, or empty for not), then month
/// names, month abbreviations, day names and day abbreviations from Sunday.
const LOCALE_FIELDS: usize = 7 + 2 * MONTHS + 2 * DAYS;

/// The table the host passes for one sheet. An index counts from 1; 0 stands
/// for no number format, or for US English.
pub(crate) struct FormatTable {
    pub(crate) locales: Vec<String>,
    /// The distinct format codes in use.
    pub(crate) codes: Vec<String>,
    /// By style id.
    pub(crate) style_codes: Vec<u32>,
    pub(crate) column_codes: Vec<u32>,
    pub(crate) column_tags: Vec<u32>,
}

/// A number as its cell shows it.
pub(crate) struct ShownNumber {
    /// `#` alone fills the cell: a date Excel cannot show, for example.
    pub(crate) text: String,
    /// Excel's color number of the section, 1 to 56; 0 without one.
    pub(crate) color: u8,
}

#[derive(Debug)]
pub(crate) struct ShownFormats {
    locales: NumberLocales,
    /// Each locale's tag, by locale index.
    tags: Vec<String>,
    codes: Vec<String>,
    style_codes: Vec<u32>,
    column_codes: Vec<u32>,
    column_tags: Vec<u32>,
    /// The ASCII and other separators any of the locales writes.
    separators: Vec<String>,
}

impl ShownFormats {
    /// `None` when an index points past its table or the locale table is not
    /// whole.
    pub(crate) fn new(table: FormatTable) -> Option<Self> {
        let (rows, rest) = table.locales.as_chunks::<LOCALE_FIELDS>();
        if !rest.is_empty() {
            return None;
        }

        let in_table = |index: u32, length: usize| usize_from_u32(index) <= length;
        let has_every_code = table
            .style_codes
            .iter()
            .chain(&table.column_codes)
            .all(|&index| in_table(index, table.codes.len()));
        let has_every_tag = table
            .column_tags
            .iter()
            .all(|&index| in_table(index, rows.len()));
        if !has_every_code || !has_every_tag {
            return None;
        }

        Some(Self {
            locales: NumberLocales::new(rows.iter().map(|row| (row[0].clone(), locale_of(row)))),
            tags: rows.iter().map(|row| row[0].clone()).collect(),
            separators: rows
                .iter()
                .flat_map(|row| [row[1].clone(), row[2].clone()])
                .collect(),
            codes: table.codes,
            style_codes: table.style_codes,
            column_codes: table.column_codes,
            column_tags: table.column_tags,
        })
    }

    pub(crate) const fn locales(&self) -> &NumberLocales {
        &self.locales
    }

    pub(crate) fn codes(&self) -> &[String] {
        &self.codes
    }

    pub(crate) fn style_codes(&self) -> &[u32] {
        &self.style_codes
    }

    pub(crate) fn column_codes(&self) -> &[u32] {
        &self.column_codes
    }

    pub(crate) fn separators(&self) -> &[String] {
        &self.separators
    }

    /// The index in [`Self::codes`] of a cell's format: its style's, else its
    /// column's. `None` for a cell without one.
    pub(crate) fn code_index(&self, style_id: u32, column: usize) -> Option<usize> {
        let index = match self.style_codes.get(usize_from_u32(style_id)) {
            Some(&index) if index != 0 => index,
            _ => *self.column_codes.get(column)?,
        };
        index.checked_sub(1).map(usize_from_u32)
    }

    /// What a cell of style `style_id` in `column` shows for `number`.
    pub(crate) fn shown(&self, number: f64, style_id: u32, column: usize) -> ShownNumber {
        let code = self
            .code_index(style_id, column)
            .map(|index| self.codes[index].as_str());
        ShownNumber {
            text: self.locales.cell_text(number, code, self.tag(column)),
            color: code.map_or(0, |written| section_color(number, written)),
        }
    }

    /// The locale tag of `column`, `None` for US English.
    pub(crate) fn tag(&self, column: usize) -> Option<&str> {
        let index = self.column_tags.get(column)?.checked_sub(1)?;
        Some(&self.tags[usize_from_u32(index)])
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
