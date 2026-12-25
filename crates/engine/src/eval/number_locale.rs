//! What a locale changes when a cell shows a number or a date.
//!
//! The languages Excel's own words are known for stand here, in [`EXCEL_LOCALES`]. Any other
//! locale comes from the host, as a row of [`LOCALE_FIELDS`] texts. The cases both sides read are in
//! `test/fixtures/number-locale-cases.json`.

use std::borrow::Cow;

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

/// Names in order with a `|` between them: one text takes less of the engine's size than an array.
type Names = Cow<'static, str>;

pub(super) fn name_at(names: &str, index: usize) -> &str {
    names.split('|').nth(index).unwrap_or_default()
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
    pub(crate) month_names: Names,
    pub(crate) month_abbreviations: Names,
    /// From Sunday, as the abbreviations.
    pub(crate) day_names: Names,
    pub(crate) day_abbreviations: Names,
    /// de-DE shows `15.01.2026  00:00:00`, where other locales show the date alone.
    pub(crate) whole_date_shows_time: bool,
}

const ENGLISH_MONTHS: Names = Cow::Borrowed(
    "January|February|March|April|May|June|July|August|September|October|November|December",
);
const ENGLISH_SHORT_MONTHS: Names =
    Cow::Borrowed("Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec");
const ENGLISH_DAYS: Names =
    Cow::Borrowed("Sunday|Monday|Tuesday|Wednesday|Thursday|Friday|Saturday");
const ENGLISH_SHORT_DAYS: Names = Cow::Borrowed("Sun|Mon|Tue|Wed|Thu|Fri|Sat");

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
    month_names: Cow::Borrowed(
        "Januar|Februar|März|April|Mai|Juni|Juli|August|September|Oktober|November|Dezember",
    ),
    month_abbreviations: Cow::Borrowed("Jan|Feb|Mrz|Apr|Mai|Jun|Jul|Aug|Sep|Okt|Nov|Dez"),
    day_names: Cow::Borrowed("Sonntag|Montag|Dienstag|Mittwoch|Donnerstag|Freitag|Samstag"),
    day_abbreviations: Cow::Borrowed("So|Mo|Di|Mi|Do|Fr|Sa"),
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
    month_names: Cow::Borrowed(
        "janvier|février|mars|avril|mai|juin|juillet|août|septembre|octobre|novembre|décembre",
    ),
    month_abbreviations: Cow::Borrowed("janv|févr|mars|avr|mai|juin|juil|août|sept|oct|nov|déc"),
    day_names: Cow::Borrowed("dimanche|lundi|mardi|mercredi|jeudi|vendredi|samedi"),
    day_abbreviations: Cow::Borrowed("dim|lun|mar|mer|jeu|ven|sam"),
    whole_date_shows_time: false,
};

struct ExcelLocale {
    /// The Windows locale ID, which a date code names in `[$-407]`.
    id: u32,
    tag: &'static str,
    locale: &'static NumberLocale,
}

/// The locales whose words and signs were read off in Excel 16.0 with Windows set to each region.
/// Windows has its own words: `Intl` abbreviates March as `Mär`, Excel as `Mrz`.
static EXCEL_LOCALES: [ExcelLocale; 4] = [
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

fn locale_of(row: &[String; LOCALE_FIELDS]) -> NumberLocale {
    const NAMES: usize = 9;
    let text = |at: usize| Cow::Owned(row[at].clone());
    let names = |from: usize, count: usize| Cow::Owned(row[NAMES + from..][..count].join("|"));
    NumberLocale {
        decimal: text(1),
        group: text(2),
        date_separator: text(3),
        short_date: text(4),
        long_time: text(5),
        long_date: text(7),
        currency: text(8),
        month_names: names(0, MONTHS),
        month_abbreviations: names(MONTHS, MONTHS),
        day_names: names(2 * MONTHS, DAYS),
        day_abbreviations: names(2 * MONTHS + DAYS, DAYS),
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

/// Every locale by its BCP 47 tag: Excel's, and those the host has passed.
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

    /// US English for an empty or unknown tag.
    pub(crate) fn get(&self, tag: &str) -> &NumberLocale {
        if tag.is_empty() {
            return &US_ENGLISH;
        }

        EXCEL_LOCALES
            .iter()
            .find(|known| known.tag == tag)
            .map(|known| known.locale)
            .or_else(|| self.passed.get(tag))
            .unwrap_or(&US_ENGLISH)
    }

    pub(crate) fn conventions(&self, tag: &str) -> Conventions {
        self.get(tag).conventions()
    }

    fn shown(&self, tag: Option<&str>) -> Shown<'_> {
        Shown(self.get(tag.unwrap_or_default()))
    }

    /// Writes a cell as `formatNumber` does: a date Excel cannot show is `#`, which fills the cell.
    pub(crate) fn cell_text(&self, number: f64, code: Option<&str>, tag: Option<&str>) -> String {
        // The Text format shows a number as General does in a cell.
        let shown_code = code
            .filter(|written| !written.is_empty() && !written.eq_ignore_ascii_case("general"))
            .unwrap_or("@");
        cell_number_text(number, shown_code, self.shown(tag))
    }

    /// Fits the text in `places` characters besides a minus sign. When none fits it is `#`, which
    /// fills the cell.
    pub(crate) fn general_text(&self, number: f64, places: usize, tag: Option<&str>) -> String {
        general_in_places(number, places).map_or_else(
            || "#".into(),
            |text| text.replacen('.', self.shown(tag).decimal(), 1),
        )
    }

    /// Writes what `formulaBarText` writes: a date in the short date, a time in the long time,
    /// whatever the cell's code, two spaces between them, and a percentage with the locale's
    /// decimal separator. Returns `None` where the formula bar shows the number as stored: any
    /// other code, and a date Excel cannot show.
    pub(crate) fn formula_bar_text(
        &self,
        number: f64,
        code: &str,
        tag: Option<&str>,
    ) -> Option<String> {
        let locale = self.get(tag.unwrap_or_default());
        let (short_date, long_time) = (&*locale.short_date, &*locale.long_time);
        let shown_code = match date_kind(code) {
            // Keep in step with `formula_bar_shows`.
            None => {
                return code.ends_with('%').then(|| {
                    let percent = significant(number * 100.0).to_string();
                    format!("{}%", localized(percent, &locale.decimal))
                });
            }
            Some(DateKind::Time) if number < 1.0 => long_time.to_owned(),
            Some(_) if number.fract() == 0.0 && !locale.whole_date_shows_time => {
                short_date.to_owned()
            }
            Some(_) => format!("{short_date}  {long_time}"),
        };
        Some(self.cell_text(number, Some(&shown_code), tag)).filter(|text| text != "#")
    }
}

pub(crate) fn formula_bar_shows(code: &str) -> bool {
    date_kind(code).is_some() || code.ends_with('%')
}

fn localized(text: String, decimal: &str) -> String {
    if decimal == "." {
        text
    } else {
        text.replacen('.', decimal, 1)
    }
}
