//! Text as Excel reads it into a cell: the number together with the number
//! format that shows it as written.

use std::borrow::Cow;

use sheetwrite_base::format_code::FormatKind;
use sheetwrite_document::CellInput;

pub use super::text_value::DateOrder;
use super::text_value::{
    date_and_time, decimal, dressed_number, folded_digits, iso_date_and_time, short_amount,
    short_decimal, starts_with_date_word, OWN_CURRENCY,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Entry {
    pub(crate) number: f64,
    pub(crate) format: EntryFormat,
}

/// What a typed text makes in a cell.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TypedInput {
    pub(crate) input: CellInput<'static>,
    /// The code of the number format that shows it as typed, empty for General.
    pub(crate) entry_code: Cow<'static, str>,
    /// The number can't hold all digits that the text has before its decimal point.
    pub(crate) loses_digits: bool,
}

/// For what needs no format.
impl From<CellInput<'static>> for TypedInput {
    fn from(input: CellInput<'static>) -> Self {
        Self {
            input,
            entry_code: Cow::Borrowed(""),
            loses_digits: false,
        }
    }
}

/// A smaller number has at most 15 digits before its decimal point, a percentage included.
const MAY_LOSE_DIGITS_FROM: f64 = 1e13;
const DIGITS_KEPT: usize = 15;

/// Whether one of the digits that became 0 was another one, such as the last of a card number.
pub(crate) fn loses_digits(text: &str, number: f64, conventions: &Conventions) -> bool {
    if number.abs() < MAY_LOSE_DIGITS_FROM {
        return false;
    }

    let digits = folded_digits(text);
    let from_first = digits.trim_start_matches(|sign: char| !sign.is_ascii_digit());
    let whole = from_first.split([conventions.decimal, 'e', 'E']).next();
    let in_whole = whole.unwrap_or_default().bytes().filter(u8::is_ascii_digit);
    in_whole
        .skip_while(|digit| *digit == b'0')
        .skip(DIGITS_KEPT)
        .any(|digit| digit != b'0')
}

/// Where a text comes from that is read for a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextSource {
    Typed,
    /// From another program.
    Pasted {
        /// The cell's format came along with the text, so the text is what it shows.
        brings_format: bool,
        runs_formulas: bool,
    },
}

/// What a text makes in a cell with a number format, `None` for General. The answer is `None`
/// when it needs a number locale that nobody has passed.
pub(crate) type ReadText<'r> = dyn Fn(&str, Option<&str>, TextSource) -> Option<TypedInput> + 'r;

/// Whether a cell with the number format `own`, `None` for General, takes the one that shows
/// an entry as it was written. Recorded in Excel 16.0: `0.00`, `#,##0` and `$#,##0.00` always
/// stay, and the other kinds give way to a percentage, an amount, a fraction, a date or a time.
pub(crate) fn takes_entry_format(own: Option<&str>, entry_code: &str) -> bool {
    own.is_none_or(|code| {
        let own_kind = FormatKind::of_code(code);
        let entry_kind = FormatKind::of_code(entry_code);
        let stays = matches!(own_kind, FormatKind::Plain | FormatKind::Currency);
        let replaces = !matches!(entry_kind, FormatKind::Plain | FormatKind::Scientific);
        !stays && replaces && own_kind != entry_kind
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum EntryFormat {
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
    /// The currency of the text's locale, such as `£` in en-GB.
    OwnBefore,
    OwnBeforeDecimals,
    OwnAfter,
    OwnAfterDecimals,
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
    pub const ALL: [Self; 29] = [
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
        Self::OwnBefore,
        Self::OwnBeforeDecimals,
        Self::OwnAfter,
        Self::OwnAfterDecimals,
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

    /// Its place in [`Self::ALL`].
    #[must_use]
    pub const fn index(self) -> u32 {
        self as u32
    }

    /// Empty for General.
    #[must_use]
    pub fn code(self, conventions: &Conventions) -> Cow<'static, str> {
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
            Self::OwnBefore => return Cow::Owned(conventions.own_amount("#,##0", true)),
            Self::OwnBeforeDecimals => return Cow::Owned(conventions.own_amount("#,##0.00", true)),
            Self::OwnAfter => return Cow::Owned(conventions.own_amount("#,##0", false)),
            Self::OwnAfterDecimals => return Cow::Owned(conventions.own_amount("#,##0.00", false)),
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

#[derive(Clone, Debug)]
pub struct Conventions {
    pub decimal: char,
    pub group: char,

    /// Read beside `/` and `-`.
    pub date_separator: char,
    pub date_order: DateOrder,

    /// A number format code.
    pub short_date: String,

    /// Read beside `$` and `€`, such as `£` or `kr`; empty for none.
    pub currency: String,
}

/// Tells a group separator that is a space from the space in `1 1/2`.
const GROUP_DIGITS: usize = 3;

impl Conventions {
    pub(crate) fn us() -> Self {
        Self {
            decimal: '.',
            group: ',',
            date_separator: '/',
            date_order: DateOrder::MonthDayYear,
            short_date: "m/d/yyyy".to_owned(),
            currency: String::new(),
        }
    }

    /// The number format of an amount in this locale's currency.
    fn own_amount(&self, number: &str, is_before: bool) -> String {
        let currency = &self.currency;
        match (currency.contains(char::is_alphabetic), is_before) {
            (true, true) => format!("\"{currency} \"{number}"),
            (true, false) => format!("{number}\" {currency}\""),
            (false, true) => format!("{currency}{number}"),
            (false, false) => format!("{number} {currency}"),
        }
    }

    /// `text` with [`OWN_CURRENCY`] for the sign of this locale's currency.
    /// `None` when `text` has that mark itself, so it is no number.
    fn marked_currency<'a>(&self, text: &'a str) -> Option<Cow<'a, str>> {
        if text.contains(OWN_CURRENCY) {
            return None;
        }

        if self.currency.is_empty() {
            return Some(Cow::Borrowed(text));
        }

        // Japanese and Chinese keyboards type the wide sign.
        let wide = text.contains('￥') && self.currency == "¥";
        let sign = if wide { "￥" } else { &self.currency };
        Some(if text.contains(sign) {
            Cow::Owned(text.replacen(sign, OWN_CURRENCY.encode_utf8(&mut [0; 4]), 1))
        } else {
            Cow::Borrowed(text)
        })
    }

    const fn has_us_signs(&self) -> bool {
        self.decimal == '.' && self.group == ',' && self.date_separator != '.'
    }

    /// The numbers and amounts that most cells hold, read directly; `None` for
    /// any other text, which the long way may read.
    pub(crate) fn read_common(&self, text: &str) -> Option<Entry> {
        if !self.has_us_signs() {
            return None;
        }

        short_decimal(text)
            .map(|number| Entry {
                number,
                format: EntryFormat::General,
            })
            .or_else(|| short_amount(text))
    }

    /// `None` when a sign of `text` is in no number of this locale.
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

    const fn is_number_sign(&self, sign: char) -> bool {
        matches!(sign, '.' | ',') || sign == self.decimal || self.groups_by(sign)
    }

    /// A locale that groups with one kind of space reads every kind.
    const fn groups_by(&self, sign: char) -> bool {
        sign == self.group || (is_space(self.group) && is_space(sign))
    }

    fn is_group_at(&self, text: &str, index: usize, sign: char) -> bool {
        if !is_space(self.group) {
            return true;
        }

        let (before, from) = text.split_at(index);
        let after = &from[sign.len_utf8()..];
        before.ends_with(|last: char| last.is_ascii_digit())
            && after.bytes().take_while(u8::is_ascii_digit).count() == GROUP_DIGITS
    }

    /// Makes the parts of a date and of a second en-US.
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

/// Whether a number, a date or a time can start as `text` does. The only words
/// in them are months, AM, PM and the sign of the locale's currency.
pub(crate) fn may_start_entry(text: &str, conventions: &Conventions) -> bool {
    let entry = text.trim_start_matches(' ');
    let currency = conventions.currency.as_str();
    let starts_with_letter = entry.starts_with(char::is_alphabetic);

    !starts_with_letter
        || starts_with_date_word(entry)
        || (!currency.is_empty() && entry.starts_with(currency))
}

/// `2026-01-15` or `2026-01-15T09:30:00`, as other programs write dates.
pub(crate) fn read_iso_date(text: &str) -> Option<Entry> {
    iso_date_and_time(text, b'T').or_else(|| iso_date_and_time(text, b' '))
}

/// Spaces may surround a number and not a date, as in a file that Excel opens.
pub(crate) fn read_entry(text: &str, conventions: &Conventions) -> Option<Entry> {
    conventions
        .read_common(text)
        .or_else(|| iso_date_and_time(text, b' '))
        .or_else(|| read_any(text, conventions))
}

/// `1/2%`, a fraction without a whole number. Excel reads it only in a cell that has a number
/// format; in any other cell, and in a file, it stays text.
pub(crate) fn percent_fraction(text: &str, conventions: &Conventions) -> Option<Entry> {
    let number = conventions.us_number(text.trim_matches(' '))?;
    (number.ends_with('%') && number.contains('/'))
        .then(|| without_whole_number(&number))
        .flatten()
}

/// `1/2` in a cell whose format shows fractions. In any other it is a date.
pub(crate) fn fraction(text: &str, conventions: &Conventions) -> Option<Entry> {
    let number = conventions.us_number(text.trim_matches(' '))?;
    (number.contains('/') && !number.contains(' '))
        .then(|| without_whole_number(&number))
        .flatten()
}

fn without_whole_number(number: &str) -> Option<Entry> {
    let (sign, fraction) = number.split_at(usize::from(number.starts_with(['+', '-'])));
    dressed_number(&format!("{sign}0 {fraction}"))
}

/// [`read_entry`] of a text in any form.
fn read_any(text: &str, conventions: &Conventions) -> Option<Entry> {
    let trimmed = text.trim_matches(' ');
    let folded = folded_digits(trimmed);
    let marked = conventions.marked_currency(&folded);
    // No number starts with a letter; a date can start with its month.
    let us_number = marked
        .as_deref()
        .filter(|amount| !amount.starts_with(|first: char| first.is_ascii_alphabetic()))
        .and_then(|amount| conventions.us_number(amount));
    if let Some(number) = us_number {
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
