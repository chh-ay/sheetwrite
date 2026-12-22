//! What a locale changes when a cell shows a number or a date: separators,
//! the names of months and days, the short and the long date and the long time. The host
//! reads them once per session, Excel's own data for en-US, en-GB, de-DE and
//! fr-FR and `Intl`'s for any other tag (`packages/core/src/number-locales.ts`),
//! and hands them to the engine as a [`NumberLocales`] table; cells then
//! format by their column's tag. TEXT keeps US English, as without a table.
//! The cases both sides read are in `test/fixtures/number-locale-cases.json`.

use rustc_hash::FxHashMap;

use super::number_format::{cell_number_text, general_in_places, significant};
use super::text_entry::{Conventions, DateOrder};

const MONTHS: usize = 12;
const DAYS: usize = 7;

/// Strings per locale in the host's packed table: tag, decimal separator,
/// group separator, date separator, short date, long time, whether the
/// formula bar shows a whole date's time (`1`, or empty for not), long date, currency sign (empty for `$` and `€`),
/// then month names, month abbreviations, day names and day abbreviations from Sunday.
pub(crate) const LOCALE_FIELDS: usize = 9 + 2 * MONTHS + 2 * DAYS;

/// The parts of showing numbers and dates that differ by locale.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NumberLocale {
    pub(crate) decimal: String,
    pub(crate) group: String,
    /// What `/` in a date code writes (`.` in de-DE).
    pub(crate) date_separator: String,
    /// The short date as a format code with a four-digit year (`dd.mm.yyyy`).
    pub(crate) short_date: String,
    /// The long time as a format code (`h:mm:ss AM/PM`, `hh:mm:ss`).
    pub(crate) long_time: String,
    /// The long date as a format code (`dddd, mmmm d, yyyy`).
    pub(crate) long_date: String,
    /// The currency's sign, read when typed; empty for `$` and `€`, which every locale reads.
    pub(crate) currency: String,
    pub(crate) month_names: [String; MONTHS],
    pub(crate) month_abbreviations: [String; MONTHS],
    /// From Sunday.
    pub(crate) day_names: [String; DAYS],
    /// From Sunday.
    pub(crate) day_abbreviations: [String; DAYS],
    /// Whether the formula bar shows a whole date with its time, `00:00:00`
    /// (`15.01.2026  00:00:00` in de-DE), where other locales show the date alone.
    pub(crate) whole_date_shows_time: bool,
}

impl NumberLocale {
    /// How text typed in this locale reads.
    pub(crate) fn conventions(&self) -> Conventions {
        let sign = |text: &str, other: char| text.chars().next().unwrap_or(other);
        let date_order = match self.short_date.chars().next() {
            Some('d') => DateOrder::DayMonthYear,
            Some('y') => DateOrder::YearMonthDay,
            _ => DateOrder::MonthDayYear,
        };

        Conventions {
            decimal: sign(&self.decimal, '.'),
            group: sign(&self.group, ','),
            date_separator: sign(&self.date_separator, '/'),
            date_order,
            short_date: self.short_date.clone(),
            currency: self.currency.clone(),
        }
    }
}

/// A locale from its packed strings.
pub(crate) fn locale_of(row: &[String; LOCALE_FIELDS]) -> NumberLocale {
    const NAMES: usize = 9;
    let name = |at: usize| row[NAMES + at].clone();
    NumberLocale {
        decimal: row[1].clone(),
        group: row[2].clone(),
        date_separator: row[3].clone(),
        short_date: row[4].clone(),
        long_time: row[5].clone(),
        long_date: row[7].clone(),
        currency: row[8].clone(),
        month_names: std::array::from_fn(name),
        month_abbreviations: std::array::from_fn(|month| name(MONTHS + month)),
        day_names: std::array::from_fn(|day| name(2 * MONTHS + day)),
        day_abbreviations: std::array::from_fn(|day| name(2 * MONTHS + DAYS + day)),
        whole_date_shows_time: !row[6].is_empty(),
    }
}

/// The locales a `[$-LCID]` tag names, by their Windows locale ID: a date
/// code with one shows that locale's month and day names.
const LCID_TAGS: [(u32, &str); 4] = [
    (0x409, "en-US"),
    (0x809, "en-GB"),
    (0x407, "de-DE"),
    (0x40C, "fr-FR"),
];
/// The locale IDs of a cell in Windows' own long date or long time, which
/// Excel's Long Date and Time buttons write: the rest of the section is ignored.
const SYSTEM_LONG_DATE: u32 = 0xF800;
const SYSTEM_LONG_TIME: u32 = 0xF400;
const US_LONG_DATE: &str = "dddd, mmmm d, yyyy";
const US_LONG_TIME: &str = "h:mm:ss AM/PM";
/// A locale ID's language and region: its low 16 bits; higher digits pick a calendar.
const LCID_MASK: u32 = 0xFFFF;

/// The session's locales by BCP 47 tag, as the host read them.
#[derive(Debug, Default)]
pub(crate) struct NumberLocales {
    by_tag: FxHashMap<String, NumberLocale>,
}

/// How a number is shown: US English when `locale` is `None`, the names a
/// `[$-407]` tag asks for when `table` has them.
#[derive(Clone, Copy, Default)]
pub(super) struct Shown<'a> {
    pub(super) locale: Option<&'a NumberLocale>,
    pub(super) table: Option<&'a NumberLocales>,
}

impl Shown<'_> {
    pub(super) fn decimal(&self) -> &str {
        self.locale.map_or(".", |locale| locale.decimal.as_str())
    }

    pub(super) fn group(&self) -> &str {
        self.locale.map_or(",", |locale| locale.group.as_str())
    }

    pub(super) fn date_separator(&self) -> &str {
        self.locale
            .map_or("/", |locale| locale.date_separator.as_str())
    }

    /// The code a date section stands for: the locale's long date for
    /// `[$-F800]`, its long time for `[$-F400]`, else `section` itself.
    pub(super) fn date_code<'s>(&'s self, section: &'s str) -> &'s str {
        match locale_id(section) {
            Some(SYSTEM_LONG_DATE) => self
                .locale
                .map_or(US_LONG_DATE, |locale| locale.long_date.as_str()),
            Some(SYSTEM_LONG_TIME) => self
                .locale
                .map_or(US_LONG_TIME, |locale| locale.long_time.as_str()),
            _ => section,
        }
    }

    /// The locale whose month and day names `section` shows: the one its
    /// `[$-407]` tag names when the table has it, else the cell's. The
    /// separators stay the cell's (read off in Excel 16.0).
    pub(super) fn names_for(&self, section: &str) -> Option<&NumberLocale> {
        let tagged = self.table.zip(locale_id(section)).and_then(|(table, id)| {
            LCID_TAGS
                .iter()
                .find(|(lcid, _)| *lcid == id & LCID_MASK)
                .and_then(|(_, tag)| table.by_tag.get(*tag))
        });
        tagged.or(self.locale)
    }
}

/// The hexadecimal locale ID of the first `[$…-LCID]` tag in `section`.
fn locale_id(section: &str) -> Option<u32> {
    let start = section.find("[$")?;
    let rest = &section[start + 2..];
    let (_, id) = rest[..rest.find(']')?].rsplit_once('-')?;
    u32::from_str_radix(id, 16).ok()
}

/// Whether a format code shows a date (day or year parts), only a time, or
/// neither, as `numberFormatDateKind` reads it.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum DateKind {
    Date,
    Time,
}

pub(crate) fn date_kind(code: &str) -> Option<DateKind> {
    let mut visible = String::with_capacity(code.len());
    let mut elapsed = false;
    let mut chars = code.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                chars.by_ref().find(|&next| next == '"');
            }
            '[' => {
                let inside: String = chars.by_ref().take_while(|&next| next != ']').collect();
                elapsed |= !inside.is_empty()
                    && inside
                        .chars()
                        .all(|next| matches!(next.to_ascii_lowercase(), 'h' | 'm' | 's'));
            }
            '\\' => {
                chars.next();
            }
            _ => visible.push(ch.to_ascii_lowercase()),
        }
    }
    if visible.contains(['#', '0', '?']) {
        return None;
    }
    if visible.contains(['d', 'y']) {
        return Some(DateKind::Date);
    }
    (visible.contains(['h', 's']) || elapsed).then_some(DateKind::Time)
}

impl NumberLocales {
    pub(crate) fn new(locales: impl IntoIterator<Item = (String, NumberLocale)>) -> Self {
        Self {
            by_tag: locales.into_iter().collect(),
        }
    }

    /// US English for a tag the table doesn't have.
    pub(crate) fn conventions(&self, tag: &str) -> Conventions {
        self.by_tag
            .get(tag)
            .map_or_else(Conventions::us, NumberLocale::conventions)
    }

    fn shown(&self, tag: Option<&str>) -> Shown<'_> {
        Shown {
            locale: tag.and_then(|name| self.by_tag.get(name)),
            table: Some(self),
        }
    }

    /// The text a cell in a column of locale `tag` shows for `number` with
    /// `code` (`None`, empty or `General` for General), as `formatNumber`
    /// writes it: a date Excel cannot show is `#`, which fills the cell.
    pub(crate) fn cell_text(&self, number: f64, code: Option<&str>, tag: Option<&str>) -> String {
        // The Text format shows a number as General does in a cell.
        let shown_code = code
            .filter(|written| !written.is_empty() && !written.eq_ignore_ascii_case("general"))
            .unwrap_or("@");
        cell_number_text(number, shown_code, self.shown(tag))
    }

    /// The text of a General cell of locale `tag` with room for `places`
    /// characters besides a minus sign: `#`, which fills the cell, when none fits.
    pub(crate) fn general_text(&self, number: f64, places: usize, tag: Option<&str>) -> String {
        general_in_places(number, places).map_or_else(
            || "#".into(),
            |text| text.replacen('.', self.shown(tag).decimal(), 1),
        )
    }

    /// The text Excel's formula bar shows for `number` in a cell of locale
    /// `tag` with a date, time or percent `code`, or `None` for any other code,
    /// where it shows the number as stored: a date in the short date, a time
    /// in the long time, whatever the cell's code, two spaces between a date
    /// and its time, and a percentage with the locale's decimal separator, as
    /// `formulaBarText` writes it. `None` too for a date Excel cannot show,
    /// whose number the formula bar shows as stored.
    pub(crate) fn formula_bar_text(
        &self,
        number: f64,
        code: &str,
        tag: Option<&str>,
    ) -> Option<String> {
        let shown = self.shown(tag);
        let (short_date, long_time, whole_date_shows_time) =
            shown
                .locale
                .map_or(("m/d/yyyy", US_LONG_TIME, false), |locale| {
                    (
                        locale.short_date.as_str(),
                        locale.long_time.as_str(),
                        locale.whole_date_shows_time,
                    )
                });
        let shown_code = match date_kind(code) {
            // Keep in step with `formula_bar_shows`.
            None => {
                return code.ends_with('%').then(|| {
                    let percent = significant(number * 100.0).to_string();
                    format!("{}%", localized(percent, shown.decimal()))
                });
            }
            Some(DateKind::Time) if number < 1.0 => long_time.to_owned(),
            Some(_) if number.fract() == 0.0 && !whole_date_shows_time => short_date.to_owned(),
            Some(_) => format!("{short_date}  {long_time}"),
        };
        Some(self.cell_text(number, Some(&shown_code), tag)).filter(|text| text != "#")
    }
}

/// Whether the formula bar shows a number with `code` as other than the
/// number as stored: a date, a time or a percentage, as
/// [`NumberLocales::formula_bar_text`] writes them.
pub(crate) fn formula_bar_shows(code: &str) -> bool {
    date_kind(code).is_some() || code.ends_with('%')
}

/// `text` with its decimal point written as `decimal`.
fn localized(text: String, decimal: &str) -> String {
    if decimal == "." {
        text
    } else {
        text.replacen('.', decimal, 1)
    }
}
