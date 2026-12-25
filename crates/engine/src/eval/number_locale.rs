//! What a locale changes when a cell shows a number or a date.
//!
//! The languages Excel's own words are known for stand here, in [`EXCEL_LOCALES`]. Any other
//! locale is passed as a row of [`LOCALE_FIELDS`] texts. The cases both sides read are in
//! `test/fixtures/number-locale-cases.json`.

use std::borrow::Cow;

use rustc_hash::FxHashMap;

use super::number_format::{cell_number_text, general_in_places, is_percent_code, significant};
use super::text_entry::{Conventions, DateOrder};

const MONTHS: usize = 12;
const DAYS: usize = 7;

/// Strings per locale in a packed table: tag, decimal separator,
/// group separator, date separator, short date, long time, whether the
/// formula bar shows a whole date's time (`1`, or empty for not), long date, currency sign (empty for `$` and `€`),
/// then month names, month abbreviations, day names and day abbreviations from Sunday.
pub(crate) const LOCALE_FIELDS: usize = 9 + 2 * MONTHS + 2 * DAYS;

/// The names of a locale's months or days, in order.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Names<const COUNT: usize> {
    /// Excel's own.
    Known(&'static [&'static str; COUNT]),
    /// Another locale's.
    Passed(Box<[String; COUNT]>),
}

impl<const COUNT: usize> Names<COUNT> {
    pub(super) fn get(&self, index: usize) -> &str {
        match self {
            Self::Known(names) => names[index],
            Self::Passed(names) => &names[index],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NumberLocale {
    pub(crate) decimal: Cow<'static, str>,
    pub(crate) group: Cow<'static, str>,
    /// What `/` in a date code writes (`.` in de-DE).
    pub(crate) date_separator: Cow<'static, str>,
    pub(crate) short_date: Cow<'static, str>,
    pub(crate) long_time: Cow<'static, str>,
    pub(crate) long_date: Cow<'static, str>,
    /// The currency's sign, read when typed; empty for `$` and `€`, which every locale reads.
    pub(crate) currency: Cow<'static, str>,
    pub(crate) month_names: Names<MONTHS>,
    pub(crate) month_abbreviations: Names<MONTHS>,
    /// From Sunday, as the abbreviations.
    pub(crate) day_names: Names<DAYS>,
    pub(crate) day_abbreviations: Names<DAYS>,
    /// de-DE shows `15.01.2026  00:00:00`, where other locales show the date alone.
    pub(crate) whole_date_shows_time: bool,
}

const ENGLISH_MONTHS: Names<MONTHS> = Names::Known(&[
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
]);
const ENGLISH_SHORT_MONTHS: Names<MONTHS> = Names::Known(&[
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
]);
const ENGLISH_DAYS: Names<DAYS> = Names::Known(&[
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
]);
const ENGLISH_SHORT_DAYS: Names<DAYS> =
    Names::Known(&["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]);

/// The default: a cell without a locale, and TEXT.
static US_ENGLISH: NumberLocale = NumberLocale {
    decimal: Cow::Borrowed("."),
    group: Cow::Borrowed(","),
    date_separator: Cow::Borrowed("/"),
    short_date: Cow::Borrowed("m/d/yyyy"),
    long_time: Cow::Borrowed("h:mm:ss AM/PM"),
    long_date: Cow::Borrowed("dddd, mmmm d, yyyy"),
    currency: Cow::Borrowed(""),
    month_names: ENGLISH_MONTHS,
    month_abbreviations: ENGLISH_SHORT_MONTHS,
    day_names: ENGLISH_DAYS,
    day_abbreviations: ENGLISH_SHORT_DAYS,
    whole_date_shows_time: false,
};

static BRITISH_ENGLISH: NumberLocale = NumberLocale {
    decimal: Cow::Borrowed("."),
    group: Cow::Borrowed(","),
    date_separator: Cow::Borrowed("/"),
    short_date: Cow::Borrowed("dd/mm/yyyy"),
    long_time: Cow::Borrowed("hh:mm:ss"),
    long_date: Cow::Borrowed("dddd, d mmmm yyyy"),
    currency: Cow::Borrowed("£"),
    month_names: ENGLISH_MONTHS,
    month_abbreviations: ENGLISH_SHORT_MONTHS,
    day_names: ENGLISH_DAYS,
    day_abbreviations: ENGLISH_SHORT_DAYS,
    whole_date_shows_time: false,
};

static GERMAN: NumberLocale = NumberLocale {
    decimal: Cow::Borrowed(","),
    group: Cow::Borrowed("."),
    date_separator: Cow::Borrowed("."),
    short_date: Cow::Borrowed("dd.mm.yyyy"),
    long_time: Cow::Borrowed("hh:mm:ss"),
    long_date: Cow::Borrowed("dddd, d. mmmm yyyy"),
    currency: Cow::Borrowed(""),
    month_names: Names::Known(&[
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ]),
    month_abbreviations: Names::Known(&[
        "Jan", "Feb", "Mrz", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez",
    ]),
    day_names: Names::Known(&[
        "Sonntag",
        "Montag",
        "Dienstag",
        "Mittwoch",
        "Donnerstag",
        "Freitag",
        "Samstag",
    ]),
    day_abbreviations: Names::Known(&["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"]),
    whole_date_shows_time: true,
};

static FRENCH: NumberLocale = NumberLocale {
    decimal: Cow::Borrowed(","),
    group: Cow::Borrowed(" "),
    date_separator: Cow::Borrowed("/"),
    short_date: Cow::Borrowed("dd/mm/yyyy"),
    long_time: Cow::Borrowed("hh:mm:ss"),
    long_date: Cow::Borrowed("dddd d mmmm yyyy"),
    currency: Cow::Borrowed(""),
    month_names: Names::Known(&[
        "janvier",
        "février",
        "mars",
        "avril",
        "mai",
        "juin",
        "juillet",
        "août",
        "septembre",
        "octobre",
        "novembre",
        "décembre",
    ]),
    month_abbreviations: Names::Known(&[
        "janv", "févr", "mars", "avr", "mai", "juin", "juil", "août", "sept", "oct", "nov", "déc",
    ]),
    day_names: Names::Known(&[
        "dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi",
    ]),
    day_abbreviations: Names::Known(&["dim", "lun", "mar", "mer", "jeu", "ven", "sam"]),
    whole_date_shows_time: false,
};

pub(super) struct ExcelLocale {
    /// The Windows locale ID, which a date code names in `[$-407]`.
    id: u32,
    pub(super) tag: &'static str,
    pub(super) locale: &'static NumberLocale,
}

/// The locales whose words and signs were read off in Excel 16.0 with Windows set to each region.
/// Windows has its own words: `Intl` abbreviates March as `Mär`, Excel as `Mrz`.
pub(super) static EXCEL_LOCALES: [ExcelLocale; 4] = [
    ExcelLocale {
        id: 0x409,
        tag: "en-US",
        locale: &US_ENGLISH,
    },
    ExcelLocale {
        id: 0x809,
        tag: "en-GB",
        locale: &BRITISH_ENGLISH,
    },
    ExcelLocale {
        id: 0x407,
        tag: "de-DE",
        locale: &GERMAN,
    },
    ExcelLocale {
        id: 0x40C,
        tag: "fr-FR",
        locale: &FRENCH,
    },
];

impl NumberLocale {
    /// US English, for a cell without a locale.
    pub(crate) fn us() -> &'static Self {
        &US_ENGLISH
    }

    /// Writes what a cell shows: a date Excel cannot show is `#`, which fills the cell.
    pub(crate) fn cell_text(&self, number: f64, code: &str) -> String {
        // The Text format shows a number as General does in a cell.
        let is_general = code.is_empty() || code.eq_ignore_ascii_case("general");
        let shown_code = if is_general { "@" } else { code };
        cell_number_text(number, shown_code, Shown(self))
    }

    /// Fits the text in `places` characters besides a minus sign. When none fits it is `#`, which
    /// fills the cell.
    pub(crate) fn general_text(&self, number: f64, places: usize) -> String {
        general_in_places(number, places)
            .map_or_else(|| "#".into(), |text| text.replacen('.', &self.decimal, 1))
    }

    /// Writes what the formula bar shows: a date in the short date, a time in the long time,
    /// whatever the cell's code, two spaces between them, and a percentage with the locale's
    /// decimal separator. Returns `None` where the formula bar shows the number as stored: any
    /// other code, and a date Excel cannot show.
    pub(crate) fn formula_bar_text(&self, number: f64, code: &str) -> Option<String> {
        let (short_date, long_time) = (&*self.short_date, &*self.long_time);
        let shown_code = match date_kind(code) {
            // Keep in step with `formula_bar_shows`.
            None => {
                return is_percent_code(code).then(|| {
                    let percent = significant(number * 100.0).to_string();
                    format!("{}%", localized(percent, &self.decimal))
                });
            }
            Some(DateKind::Time) if number < 1.0 => long_time.to_owned(),
            Some(_) if number.fract() == 0.0 && !self.whole_date_shows_time => {
                short_date.to_owned()
            }
            Some(_) => format!("{short_date}  {long_time}"),
        };

        Some(self.cell_text(number, &shown_code)).filter(|text| text != "#")
    }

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
            short_date: self.short_date.to_string(),
            currency: self.currency.to_string(),
        }
    }
}

fn passed_names<const COUNT: usize>(row: &[String; LOCALE_FIELDS], start: usize) -> Names<COUNT> {
    Names::Passed(Box::new(std::array::from_fn(|index| {
        row[start + index].clone()
    })))
}

fn locale_of(row: &[String; LOCALE_FIELDS]) -> NumberLocale {
    const NAMES: usize = 9;
    let text = |at: usize| Cow::Owned(row[at].clone());
    NumberLocale {
        decimal: text(1),
        group: text(2),
        date_separator: text(3),
        short_date: text(4),
        long_time: text(5),
        long_date: text(7),
        currency: text(8),
        month_names: passed_names(row, NAMES),
        month_abbreviations: passed_names(row, NAMES + MONTHS),
        day_names: passed_names(row, NAMES + 2 * MONTHS),
        day_abbreviations: passed_names(row, NAMES + 2 * MONTHS + DAYS),
        whole_date_shows_time: !row[6].is_empty(),
    }
}

/// Excel's Long Date and Time buttons write these: the rest of the section is ignored.
const SYSTEM_LONG_DATE: u32 = 0xF800;
const SYSTEM_LONG_TIME: u32 = 0xF400;

/// The locale that a cell or TEXT shows its value in.
#[derive(Clone, Copy)]
pub(super) struct Shown<'a>(&'a NumberLocale);

impl Default for Shown<'_> {
    fn default() -> Self {
        Self(&US_ENGLISH)
    }
}

impl<'a> Shown<'a> {
    pub(super) fn decimal(self) -> &'a str {
        &self.0.decimal
    }

    pub(super) fn group(self) -> &'a str {
        &self.0.group
    }

    pub(super) fn date_separator(self) -> &'a str {
        &self.0.date_separator
    }

    /// Returns the locale's long date for `[$-F800]`, its long time for `[$-F400]`, else `section`
    /// itself.
    pub(super) fn date_code(self, section: &'a str) -> &'a str {
        match locale_id(section) {
            Some(SYSTEM_LONG_DATE) => &self.0.long_date,
            Some(SYSTEM_LONG_TIME) => &self.0.long_time,
            _ => section,
        }
    }

    /// Returns the locale that the `[$-407]` tag names when Excel's words for it are known, else the
    /// cell's. The separators stay the cell's (Excel 16.0).
    pub(super) fn names_for(self, section: &str) -> &'a NumberLocale {
        /// Higher digits pick a calendar.
        const LCID_MASK: u32 = 0xFFFF;
        /// `[$-7]` names German without a region (Excel 16.0).
        const LANGUAGE_MASK: u32 = 0x3FF;

        let named = locale_id(section).and_then(|id| {
            let lcid = id & LCID_MASK;
            EXCEL_LOCALES
                .iter()
                .find(|known| known.id == lcid || known.id & LANGUAGE_MASK == lcid)
        });
        named.map_or(self.0, |known| known.locale)
    }
}

fn locale_id(section: &str) -> Option<u32> {
    let start = section.find("[$")?;
    let rest = &section[start + 2..];
    let (_, id) = rest[..rest.find(']')?].rsplit_once('-')?;
    u32::from_str_radix(id, 16).ok()
}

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

/// Locales by their BCP 47 tag: Excel's, and those passed to it.
#[derive(Debug, Default)]
pub(crate) struct NumberLocales {
    passed: FxHashMap<String, NumberLocale>,
}

impl NumberLocales {
    /// Returns `None` when the packed table is not whole.
    pub(crate) fn new(packed: &[String]) -> Option<Self> {
        let (rows, rest) = packed.as_chunks::<LOCALE_FIELDS>();
        rest.is_empty().then(|| Self {
            passed: rows
                .iter()
                .map(|row| (row[0].clone(), locale_of(row)))
                .collect(),
        })
    }

    /// US English for an empty tag. Returns `None` for a locale that is neither Excel's nor passed:
    /// its numbers must not show in another one.
    pub(crate) fn get(&self, tag: &str) -> Option<&NumberLocale> {
        if tag.is_empty() {
            return Some(NumberLocale::us());
        }

        EXCEL_LOCALES
            .iter()
            .find(|known| known.tag == tag)
            .map(|known| known.locale)
            .or_else(|| self.passed.get(tag))
    }
}

pub(crate) fn formula_bar_shows(code: &str) -> bool {
    date_kind(code).is_some() || is_percent_code(code)
}

fn localized(text: String, decimal: &str) -> String {
    if decimal == "." {
        text
    } else {
        text.replacen('.', decimal, 1)
    }
}
