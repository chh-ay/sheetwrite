//! Text as Excel reads it into a cell, from a file it opens or as typed: the
//! number together with the number format that shows it as written. The
//! forms are the ones of [`super::text_value`]; a [`Conventions`] adds a
//! locale's separators and the order of its dates. The formats were recorded
//! in Excel 16.0 (en-US) by opening a file with one form per line.

use std::borrow::Cow;

pub(crate) use super::text_value::DateOrder;
use super::text_value::{date_and_time, decimal, dressed_number, folded_digits};

/// A number and the format its cell gets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Entry {
    pub(crate) number: f64,
    pub(crate) format: EntryFormat,
}

/// The number formats that an entry can give its cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum EntryFormat {
    General,
    Grouped,
    GroupedDecimals,
    Scientific,
    Percent,
    PercentDecimals,
    Dollar,
    DollarDecimals,
    EuroBefore,
    EuroBeforeDecimals,
    EuroAfter,
    EuroAfterDecimals,
    Fraction,
    FractionTwoDigits,
    ShortDate,
    ShortDateTime,
    DayMonth,
    MonthYear,
    DayMonthYear,
    Time,
    TimeSeconds,
    TimeFraction,
    LongTime,
    ClockTime,
    ClockTimeSeconds,
}

impl EntryFormat {
    pub(crate) const ALL: [Self; 25] = [
        Self::General,
        Self::Grouped,
        Self::GroupedDecimals,
        Self::Scientific,
        Self::Percent,
        Self::PercentDecimals,
        Self::Dollar,
        Self::DollarDecimals,
        Self::EuroBefore,
        Self::EuroBeforeDecimals,
        Self::EuroAfter,
        Self::EuroAfterDecimals,
        Self::Fraction,
        Self::FractionTwoDigits,
        Self::ShortDate,
        Self::ShortDateTime,
        Self::DayMonth,
        Self::MonthYear,
        Self::DayMonthYear,
        Self::Time,
        Self::TimeSeconds,
        Self::TimeFraction,
        Self::LongTime,
        Self::ClockTime,
        Self::ClockTimeSeconds,
    ];

    /// The format's code in a cell style; empty for General.
    pub(crate) fn code(self, conventions: &Conventions) -> Cow<'static, str> {
        Cow::Borrowed(match self {
            Self::General => "",
            Self::Grouped => "#,##0",
            Self::GroupedDecimals => "#,##0.00",
            Self::Scientific => "0.00E+00",
            Self::Percent => "0%",
            Self::PercentDecimals => "0.00%",
            Self::Dollar => "$#,##0_);[Red]($#,##0)",
            Self::DollarDecimals => "$#,##0.00_);[Red]($#,##0.00)",
            Self::EuroBefore => "[$€-2] #,##0;[Red]-[$€-2] #,##0",
            Self::EuroBeforeDecimals => "[$€-2] #,##0.00;[Red]-[$€-2] #,##0.00",
            Self::EuroAfter => "#,##0 [$€-1];[Red]-#,##0 [$€-1]",
            Self::EuroAfterDecimals => "#,##0.00 [$€-1];[Red]-#,##0.00 [$€-1]",
            Self::Fraction => "# ?/?",
            Self::FractionTwoDigits => "# ??/??",
            Self::ShortDate => return Cow::Owned(conventions.short_date.clone()),
            Self::ShortDateTime => return Cow::Owned(format!("{} h:mm", conventions.short_date)),
            Self::DayMonth => "d-mmm",
            Self::MonthYear => "mmm-yy",
            Self::DayMonthYear => "d-mmm-yy",
            Self::Time => "h:mm",
            Self::TimeSeconds => "h:mm:ss",
            Self::TimeFraction => "mm:ss.0",
            Self::LongTime => "[h]:mm:ss",
            Self::ClockTime => "h:mm AM/PM",
            Self::ClockTimeSeconds => "h:mm:ss AM/PM",
        })
    }

    /// Whether the format shows a day.
    pub(crate) const fn is_date(self) -> bool {
        matches!(
            self,
            Self::ShortDate
                | Self::ShortDateTime
                | Self::DayMonth
                | Self::MonthYear
                | Self::DayMonthYear
        )
    }

    pub(crate) const fn is_time(self) -> bool {
        matches!(
            self,
            Self::Time
                | Self::TimeSeconds
                | Self::TimeFraction
                | Self::LongTime
                | Self::ClockTime
                | Self::ClockTimeSeconds
        )
    }
}

/// How a locale writes numbers and dates.
#[derive(Clone, Debug)]
pub(crate) struct Conventions {
    pub(crate) decimal: char,
    pub(crate) group: char,
    /// Read beside `/` and `-`, which every locale has.
    pub(crate) date_separator: char,
    pub(crate) date_order: DateOrder,
    /// The format code of a short date.
    pub(crate) short_date: String,
}

/// The digits a group separator that is a space must have after it, so that
/// the space of `1 1/2` is none.
const GROUP_DIGITS: usize = 3;

impl Conventions {
    pub(crate) fn us() -> Self {
        Self {
            decimal: '.',
            group: ',',
            date_separator: '/',
            date_order: DateOrder::MonthDayYear,
            short_date: "m/d/yyyy".to_owned(),
        }
    }

    /// Whether text needs no change for the readers, which read en-US signs.
    const fn has_us_signs(&self) -> bool {
        self.decimal == '.' && self.group == ',' && self.date_separator != '.'
    }

    /// `text` with en-US separators; `None` when it has one that no number
    /// has here.
    pub(crate) fn us_number<'a>(&self, text: &'a str) -> Option<Cow<'a, str>> {
        if self.has_us_signs() || !text.contains(|sign: char| self.is_number_sign(sign)) {
            return Some(Cow::Borrowed(text));
        }
        let mut number = String::with_capacity(text.len());
        for (index, sign) in text.char_indices() {
            let converted = if sign == self.decimal {
                '.'
            } else if self.groups_by(sign) && self.is_group_at(text, index, sign) {
                ','
            } else if matches!(sign, '.' | ',') {
                return None;
            } else {
                sign
            };
            number.push(converted);
        }
        Some(Cow::Owned(number))
    }

    fn is_number_sign(&self, sign: char) -> bool {
        matches!(sign, '.' | ',') || sign == self.decimal || self.groups_by(sign)
    }

    /// A locale that groups with one kind of space reads every kind.
    fn groups_by(&self, sign: char) -> bool {
        sign == self.group || (is_space(self.group) && is_space(sign))
    }

    fn is_group_at(&self, text: &str, index: usize, sign: char) -> bool {
        if !is_space(self.group) {
            return true;
        }
        let (before, from) = text.split_at(index);
        let after = from.get(sign.len_utf8()..).unwrap_or_default();
        before.ends_with(|last: char| last.is_ascii_digit())
            && after.bytes().take_while(u8::is_ascii_digit).count() == GROUP_DIGITS
    }

    /// `text` with `/` between the parts of a date and `.` before a fraction
    /// of a second.
    fn us_date<'a>(&self, text: &'a str) -> Cow<'a, str> {
        if self.has_us_signs() {
            return Cow::Borrowed(text);
        }
        let mut date = String::with_capacity(text.len());
        let mut characters = text.chars().peekable();
        while let Some(sign) = characters.next() {
            let ends_seconds = sign == self.decimal
                && sign != '.'
                && characters.peek().is_some_and(char::is_ascii_digit);
            date.push(if sign == self.date_separator {
                '/'
            } else if ends_seconds {
                '.'
            } else {
                sign
            });
        }
        Cow::Owned(date)
    }
}

const fn is_space(sign: char) -> bool {
    matches!(sign, ' ' | '\u{A0}' | '\u{202F}')
}

/// What Excel makes of `text` in a General cell when it is a number, a date
/// or a time; `None` when the cell keeps the text. Spaces may surround a
/// number and not a date, as in a file that Excel opens.
pub(crate) fn read_entry(text: &str, conventions: &Conventions) -> Option<Entry> {
    let folded = folded_digits(text.trim_matches(' '));
    if let Some(number) = conventions.us_number(&folded) {
        if let Some(value) = decimal(&number) {
            let is_scientific = number.contains(['e', 'E']);
            return Some(Entry {
                number: value,
                format: if is_scientific {
                    EntryFormat::Scientific
                } else {
                    EntryFormat::General
                },
            });
        }
        if let Some(entry) = dressed_number(&number) {
            return Some(entry);
        }
    }
    if folded.len() != text.len() && text.is_ascii() {
        return None;
    }
    date_and_time(&conventions.us_date(&folded), conventions.date_order)
}

#[cfg(test)]
#[path = "text_entry_tests.rs"]
pub(crate) mod tests;
