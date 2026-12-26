//! Excel's reading of text as a number, which arithmetic, number arguments
//! and VALUE share (en-US, checked in Excel 16.0): a decimal number with a
//! sign, `$` or `€`, parentheses for a negative and `%`; a whole number and
//! a fraction (`1 1/2`); a date in digits or with a month name; a time; or a
//! date and a time. Only the space character may surround the text, and the
//! digits of the scripts in [`NATIVE_ZEROS`] read as 0–9.

use std::borrow::Cow;

use sheetwrite_base::number::ExcelDecimal;

use crate::convert::{fits, flush_subnormal};

use super::text_entry::{Entry, EntryFormat};
use crate::calculate::date::exact_date;
use crate::calculate::date::excel_date_parts;
use crate::calculate::date::host_clock_serial;

/// Text that reads as this magnitude or more is text: `9.99999999999999E307`
/// is a number and `1E308` is not.
const MAGNITUDE_LIMIT: f64 = 1e308;
/// A nonzero magnitude below this is text, and one from here up to the
/// smallest normal number reads as 0: `1E-309` is 0, `9.99999999999999E-310`
/// is text.
const MAGNITUDE_SMALLEST: f64 = 1e-309;
/// A zero written with an exponent this large either way is text (`0E309`,
/// `0E-309`), while `0E308` is 0.
const ZERO_EXPONENT_LIMIT: i32 = 309;

/// The number `text` reads as, or `None` when Excel keeps it as text.
#[inline]
pub(super) fn read_number(text: &str) -> Option<f64> {
    let trimmed = text.trim_matches(' ');
    if let Some(number) = decimal(trimmed) {
        return Some(number);
    }
    read_dressed(trimmed)
}

/// The order of the parts of a date in digits that doesn't start with a
/// four-digit year.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateOrder {
    MonthDayYear,
    DayMonthYear,
    YearMonthDay,
}

/// The serial `text` reads as when it is a date, a time, or both, the
/// forms DATEVALUE and TIMEVALUE take: a number, a currency amount or a
/// fraction is `None` (Excel 16.0: `DATEVALUE("45000")` is `#VALUE!`).
pub(super) fn read_date_time(text: &str) -> Option<f64> {
    let folded = folded_digits(text.trim_matches(' '));
    date_and_time(&folded, DateOrder::MonthDayYear).map(|entry| entry.number)
}

/// Every form but a plain decimal number. Kept out of line: arithmetic
/// reads numbers and plain decimals far more often than these.
#[cold]
#[inline(never)]
fn read_dressed(trimmed: &str) -> Option<f64> {
    let folded = folded_digits(trimmed);
    dressed_number(&folded)
        .or_else(|| date_and_time(&folded, DateOrder::MonthDayYear))
        .map(|entry| entry.number)
}

/// The digits of a number that `f64` holds exactly, and the powers of ten that
/// divide it with one rounding, as reading its text rounds.
const EXACT_DIGITS: usize = 15;
const POWERS_OF_TEN: [f64; EXACT_DIGITS + 1] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
];

/// Digits with at most one decimal point, read in one pass.
#[derive(Default)]
struct ShortDecimal {
    value: f64,
    digits: usize,
    decimals: Option<usize>,
}

impl ShortDecimal {
    /// `None` for a byte that can't come next.
    fn push(&mut self, byte: u8) -> Option<()> {
        match byte {
            b'0'..=b'9' => {
                self.value = self.value * 10.0 + f64::from(byte - b'0');
                self.digits += 1;
                self.decimals = self.decimals.map(|count| count + 1);
            }
            b'.' if self.decimals.is_none() => self.decimals = Some(0),
            _ => return None,
        }

        Some(())
    }

    fn number(&self, is_negative: bool) -> Option<f64> {
        if self.digits == 0 || self.digits > EXACT_DIGITS {
            return None;
        }

        let number = self.value / POWERS_OF_TEN[self.decimals.unwrap_or(0)];
        // Text has no negative zero.
        Some(if is_negative && number != 0.0 {
            -number
        } else {
            number
        })
    }
}

/// A plain decimal of few digits, as most numbers in cells are: the same as
/// [`decimal`] gives, or `None` for any other text.
pub(super) fn short_decimal(text: &str) -> Option<f64> {
    let (is_negative, digits) = text
        .strip_prefix('-')
        .map_or((false, text), |digits| (true, digits));
    let mut read = ShortDecimal::default();
    for byte in digits.bytes() {
        read.push(byte)?;
    }

    read.number(is_negative)
}

/// `$1,234.50`, `-$5` and `1,234`: the same as [`dressed_number`] gives, or
/// `None` for any other text.
pub(super) fn short_amount(text: &str) -> Option<Entry> {
    let (is_negative, amount) = text
        .strip_prefix('-')
        .map_or((false, text), |amount| (true, amount));
    let (is_dollar, digits) = amount
        .strip_prefix('$')
        .map_or((false, amount), |digits| (true, digits));

    let mut read = ShortDecimal::default();
    let mut grouped_from = None;
    for byte in digits.bytes() {
        let is_whole_group = grouped_from.is_none_or(|from| read.digits - from == GROUP_DIGITS);
        match byte {
            b',' if read.decimals.is_none() && read.digits > 0 && is_whole_group => {
                // `1234,567` has no first group, and `0,123` is no number of thousands.
                if grouped_from.is_none() && (read.digits > GROUP_DIGITS || digits.starts_with('0'))
                {
                    return None;
                }

                grouped_from = Some(read.digits);
            }
            b'.' if !is_whole_group => return None,
            _ => read.push(byte)?,
        }
    }

    let whole_digits = read.digits - read.decimals.unwrap_or(0);
    let is_whole_group = grouped_from.is_none_or(|from| whole_digits - from == GROUP_DIGITS);
    if !is_whole_group || read.decimals == Some(0) || !(is_dollar || grouped_from.is_some()) {
        return None;
    }

    Some(Entry {
        number: read.number(is_negative)?,
        format: match (is_dollar, read.decimals.is_some()) {
            (true, false) => EntryFormat::Dollar,
            (true, true) => EntryFormat::DollarDecimals,
            (false, false) => EntryFormat::Grouped,
            (false, true) => EntryFormat::GroupedDecimals,
        },
    })
}

/// `2026-01-15`, and with `between` before the time `2026-01-15 09:30` or
/// `09:30:15`: the same as [`date_and_time`] gives, or `None` for any other text.
pub(super) fn iso_date_and_time(text: &str, between: u8) -> Option<Entry> {
    let bytes = text.as_bytes();
    let has_time = match bytes.len() {
        10 => false,
        16 | 19 => true,
        _ => return None,
    };

    let digits = |from: usize, count: usize| {
        let part = &bytes[from..from + count];
        part.iter().try_fold(0u32, |value, byte| {
            byte.is_ascii_digit()
                .then(|| value * 10 + u32::from(byte - b'0'))
        })
    };
    let has = |at: usize, sign: u8| bytes[at] == sign;
    if !has(4, b'-') || !has(7, b'-') {
        return None;
    }

    let year = digits(0, 4).filter(|&year| year >= 1900)?;
    let month = digits(5, 2).filter(|month| (1..=12).contains(month))?;
    let day = exact_date(i64::from(year), i64::from(month), i64::from(digits(8, 2)?))?;
    if !has_time {
        return Some(Entry {
            number: day,
            format: EntryFormat::ShortDate,
        });
    }

    if !has(10, between) || !has(13, b':') || (bytes.len() == 19 && !has(16, b':')) {
        return None;
    }

    let hour = digits(11, 2).filter(|&hour| hour < 24)?;
    let minute = digits(14, 2).filter(|&minute| minute < 60)?;
    let second = if bytes.len() == 19 { digits(17, 2)? } else { 0 };
    let seconds = f64::from(hour * 3600 + minute * 60 + second);
    (second < 60).then_some(Entry {
        number: day + seconds * MILLISECONDS_PER_SECOND / MILLISECONDS_PER_DAY,
        format: EntryFormat::ShortDateTime,
    })
}

/// A decimal in Rust float syntax, kept to 15 significant digits, within
/// the range Excel reads from text.
pub(super) fn decimal(text: &str) -> Option<f64> {
    match ExcelDecimal::read(text)? {
        ExcelDecimal::Zero => zero_exponent_fits(text).then_some(0.0),
        ExcelDecimal::TooSmall(number) => (number.abs() >= MAGNITUDE_SMALLEST).then_some(0.0),
        ExcelDecimal::Number(number) => (number.abs() < MAGNITUDE_LIMIT).then_some(number),
    }
}

fn zero_exponent_fits(text: &str) -> bool {
    text.split_once(['e', 'E']).is_none_or(|(_, exponent)| {
        exponent
            .parse::<i32>()
            .is_ok_and(|power| power.abs() < ZERO_EXPONENT_LIMIT)
    })
}

/// The zero of each script whose digits Excel reads as 0–9. Checked in
/// Excel 16.0 for every script with decimal digits in the Basic
/// Multilingual Plane: N'Ko, Sinhala, Myanmar Shan, the scripts after
/// Mongolian, fullwidth digits and digits outside that plane are text.
const NATIVE_ZEROS: [u32; 17] = [
    0x0660, 0x06F0, 0x0966, 0x09E6, 0x0A66, 0x0AE6, 0x0B66, 0x0BE6, 0x0C66, 0x0CE6, 0x0D66, 0x0E50,
    0x0ED0, 0x0F20, 0x1040, 0x17E0, 0x1810,
];

/// `text` with native digits as ASCII ones (`١٢٣` is 123, `1٢3` too).
pub(super) fn folded_digits(text: &str) -> Cow<'_, str> {
    if text.is_ascii() {
        return Cow::Borrowed(text);
    }
    Cow::Owned(
        text.chars()
            .map(|character| native_digit(character).unwrap_or(character))
            .collect(),
    )
}

fn native_digit(character: char) -> Option<char> {
    let code = u32::from(character);
    NATIVE_ZEROS
        .iter()
        .find_map(|&zero| code.checked_sub(zero).filter(|&digit| digit < 10))
        .and_then(|digit| char::from_digit(digit, 10))
}

/// The marks around a number. Each may appear once; spaces may separate
/// them from each other and from the number.
#[derive(Default)]
struct Dress {
    negative: Option<bool>,
    currency: Option<Currency>,
    open: bool,
    close: bool,
    percent: bool,
}

/// A currency mark and its place, which a cell's format repeats.
#[derive(Clone, Copy)]
enum Currency {
    Dollar,
    EuroBefore,
    EuroAfter,
    OwnBefore,
    OwnAfter,
}

/// Stands for the currency sign of a locale, which can be several letters.
pub(super) const OWN_CURRENCY: char = '¤';

impl Dress {
    /// Takes `mark` before the number: `Some(false)` when it is no mark,
    /// `None` when it may not appear there. A sign and parentheses never
    /// combine (`(-5)` and `-(5)` are text).
    fn take_prefix(&mut self, mark: char) -> Option<bool> {
        let taken = match mark {
            '+' | '-' => !self.open && self.negative.replace(mark == '-').is_none(),
            '(' => self.negative.is_none() && !std::mem::replace(&mut self.open, true),
            '$' => self.currency.replace(Currency::Dollar).is_none(),
            '€' => self.currency.replace(Currency::EuroBefore).is_none(),
            OWN_CURRENCY => self.currency.replace(Currency::OwnBefore).is_none(),
            '%' => !std::mem::replace(&mut self.percent, true),
            _ => return Some(false),
        };
        taken.then_some(true)
    }

    /// Takes `mark` after the number, as [`Dress::take_prefix`]: `$` comes
    /// only before it, `€` on either side.
    fn take_suffix(&mut self, mark: char) -> Option<bool> {
        let taken = match mark {
            ')' => self.open && !std::mem::replace(&mut self.close, true),
            '€' => self.currency.replace(Currency::EuroAfter).is_none(),
            OWN_CURRENCY => self.currency.replace(Currency::OwnAfter).is_none(),
            '%' => !std::mem::replace(&mut self.percent, true),
            _ => return Some(false),
        };
        taken.then_some(true)
    }

    /// `unsigned` with these marks; a currency and `%` never combine.
    fn apply(&self, unsigned: f64) -> Option<f64> {
        if self.open != self.close || (self.currency.is_some() && self.percent) {
            return None;
        }
        let scaled = if self.percent {
            flush_subnormal(hundredth(unsigned)?)
        } else {
            unsigned
        };
        let negative = self.open || self.negative == Some(true);
        Some(if negative && scaled != 0.0 {
            -scaled
        } else {
            scaled
        })
    }

    /// The format Excel gives a cell whose entry has these marks around
    /// `body`: an exponent wins, then a fraction without `%`, the marks and a
    /// group separator.
    fn format(&self, body: &str) -> EntryFormat {
        let has_decimals = body.contains('.');
        let pick = |whole, decimals| if has_decimals { decimals } else { whole };
        if body.contains(['e', 'E']) {
            return EntryFormat::Scientific;
        }

        if let Some((_, denominator)) = body.split_once('/') {
            return if self.percent {
                EntryFormat::PercentDecimals
            } else if denominator.len() > 1 {
                EntryFormat::FractionTwoDigits
            } else {
                EntryFormat::Fraction
            };
        }

        match self.currency {
            Some(Currency::Dollar) => pick(EntryFormat::Dollar, EntryFormat::DollarDecimals),
            Some(Currency::EuroBefore) => {
                pick(EntryFormat::EuroBefore, EntryFormat::EuroBeforeDecimals)
            }
            Some(Currency::EuroAfter) => {
                pick(EntryFormat::EuroAfter, EntryFormat::EuroAfterDecimals)
            }
            Some(Currency::OwnBefore) => {
                pick(EntryFormat::OwnBefore, EntryFormat::OwnBeforeDecimals)
            }
            Some(Currency::OwnAfter) => pick(EntryFormat::OwnAfter, EntryFormat::OwnAfterDecimals),
            None if self.percent => pick(EntryFormat::Percent, EntryFormat::PercentDecimals),
            None if body.contains(',') => pick(EntryFormat::Grouped, EntryFormat::GroupedDecimals),
            None => EntryFormat::General,
        }
    }
}

/// A hundredth of `number` as Excel reads `1999%`: it moves the decimal point
/// of the text and rounds once. Dividing by 100 rounds the number twice.
fn hundredth(number: f64) -> Option<f64> {
    format!("{number}e-2").parse().ok()
}

/// A decimal number or a whole number and a fraction, with its marks
/// (`($1,234.50)`, `-€5`, `(5)%`, `$1 1/2`).
pub(super) fn dressed_number(text: &str) -> Option<Entry> {
    let mut dress = Dress::default();
    let mut body = text;
    loop {
        body = body.trim_start_matches(' ');
        let mut characters = body.chars();
        if !dress.take_prefix(characters.next()?)? {
            break;
        }
        body = characters.as_str();
    }
    loop {
        body = body.trim_end_matches(' ');
        let mut characters = body.chars();
        if !dress.take_suffix(characters.next_back()?)? {
            break;
        }
        body = characters.as_str();
    }
    let unsigned = if body.contains('/') {
        mixed_fraction(body)?
    } else {
        grouped_decimal(body)?
    };
    Some(Entry {
        number: dress.apply(unsigned)?,
        format: dress.format(body),
    })
}

/// An unsigned decimal with optional `,` group separators (`1,234.5`).
fn grouped_decimal(body: &str) -> Option<f64> {
    if !body.starts_with(|character: char| character.is_ascii_digit() || character == '.') {
        return None;
    }
    if !body.contains(',') {
        return decimal(body);
    }
    if !whole_groups(body) {
        return None;
    }
    decimal(&body.replace(',', ""))
}

/// The fewest digits after a group separator.
const GROUP_DIGITS: usize = 3;

/// Whether each `,` comes before the decimal point, follows a digit and
/// comes before at least three digits, as Excel needs to read it as a group
/// separator: `1,500` and `1,5000` are numbers, `1,5` and `12,34,567` are
/// text.
fn whole_groups(text: &str) -> bool {
    let (integer, fraction) = text.split_once('.').unwrap_or((text, ""));
    let mut groups = integer.split(',');
    let first_ends_in_digit = groups
        .next()
        .is_some_and(|first| first.ends_with(|character: char| character.is_ascii_digit()));
    let rest_are_whole =
        groups.all(|group| group.bytes().take_while(u8::is_ascii_digit).count() >= GROUP_DIGITS);
    first_ends_in_digit && rest_are_whole && !fraction.contains(',')
}

/// The largest numerator or denominator of a fraction: `1 32767/2` is a
/// number, `1 32768/2` is text.
const FRACTION_PART_MAX: u32 = 32_767;

/// A whole number, one space and a fraction (`1 1/2`, `0 3/4`, `1 3/2`).
fn mixed_fraction(body: &str) -> Option<f64> {
    let (whole, fraction) = body.split_once(' ')?;
    if whole.contains(['.', 'e', 'E']) {
        return None;
    }
    let (numerator, denominator) = fraction.split_once('/')?;
    let whole_number = grouped_decimal(whole)?;
    let numerator_number = fraction_part(numerator)?;
    let denominator_number = fraction_part(denominator)?;
    (denominator_number > 0)
        .then(|| whole_number + f64::from(numerator_number) / f64::from(denominator_number))
}

fn fraction_part(digits: &str) -> Option<u32> {
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits
        .parse::<u32>()
        .ok()
        .filter(|&part| part <= FRACTION_PART_MAX)
}

/// A run of digits: the value of its first [`DIGITS_KEPT`] digits and how
/// many digits it has.
#[derive(Clone, Copy)]
struct Digits {
    value: u32,
    count: u8,
}

/// Digits read into a value; a fraction of a second rounds to milliseconds,
/// so later digits never change a result.
const DIGITS_KEPT: u8 = 9;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Meridiem {
    Am,
    Pm,
}

#[derive(Clone, Copy)]
enum Token {
    /// A run of digits, in [`Placed::digits`].
    Number,
    /// A month from 1, written as at least its first three letters
    /// (`Sept`, `Febr`, `January`).
    Month(u8),
    Slash,
    Dash,
    Comma,
    Colon,
    Dot,
    Meridiem(Meridiem),
}

/// A token, its digits when it is a number, and whether a space comes
/// right before it.
#[derive(Clone, Copy)]
struct Placed {
    token: Token,
    digits: Digits,
    spaced: bool,
}

impl Placed {
    fn number(&self) -> Option<Digits> {
        matches!(self.token, Token::Number).then_some(self.digits)
    }

    const fn separates(&self) -> bool {
        matches!(self.token, Token::Slash | Token::Dash)
    }
}

/// The most tokens a date and time has: `1/31/2024 1:30:15.25 PM` has 13.
const TOKEN_LIMIT: usize = 13;

const NO_DIGITS: Digits = Digits { value: 0, count: 0 };

const NO_TOKEN: Placed = Placed {
    token: Token::Comma,
    digits: NO_DIGITS,
    spaced: false,
};

/// The tokens of a date or time text, or `None` for any other character or
/// for more than [`TOKEN_LIMIT`] tokens.
fn tokens(text: &str, list: &mut [Placed; TOKEN_LIMIT]) -> Option<usize> {
    let mut count = 0;
    let mut rest = text;
    let mut spaced = false;
    while let Some(first) = rest.bytes().next() {
        let mut digits = NO_DIGITS;
        let (token, length) = match first {
            b' ' => {
                spaced = true;
                rest = &rest[1..];
                continue;
            }
            b'0'..=b'9' => {
                let (number, length) = number_digits(rest);
                digits = number;
                (Token::Number, length)
            }
            b'a'..=b'z' | b'A'..=b'Z' => word_token(rest)?,
            b'/' => (Token::Slash, 1),
            b'-' => (Token::Dash, 1),
            b',' => (Token::Comma, 1),
            b':' => (Token::Colon, 1),
            b'.' => (Token::Dot, 1),
            _ => return None,
        };
        *list.get_mut(count)? = Placed {
            token,
            digits,
            spaced,
        };
        count += 1;
        spaced = false;
        rest = &rest[length..];
    }
    Some(count)
}

fn number_digits(text: &str) -> (Digits, usize) {
    let length = text.bytes().take_while(u8::is_ascii_digit).count();
    let mut value = 0u32;
    for digit in text
        .bytes()
        .take(usize::from(DIGITS_KEPT))
        .take_while(u8::is_ascii_digit)
    {
        value = value * 10 + u32::from(digit - b'0');
    }
    // Every limit on the count is far below 255, so a longer run may stop there.
    let count = u8::try_from(length).unwrap_or(u8::MAX);
    (Digits { value, count }, length)
}

const MONTH_NAMES: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// The fewest letters of a month name Excel reads (`Ju` and `Ma` are text).
const MONTH_LETTERS_MIN: usize = 3;

/// Whether `text` starts with a month, AM or PM.
pub(super) fn starts_with_date_word(text: &str) -> bool {
    let first = text.as_bytes().first().map(u8::to_ascii_lowercase);
    // Most words fail at their first letter: only these start a month, AM or PM.
    let may_be_one = matches!(
        first,
        Some(b'a' | b'd' | b'f' | b'j' | b'm' | b'n' | b'o' | b'p' | b's')
    );
    may_be_one && word_token(text).is_some()
}

fn word_token(text: &str) -> Option<(Token, usize)> {
    let length = text.bytes().take_while(u8::is_ascii_alphabetic).count();
    let word = &text[..length];
    let is = |name: &str| word.eq_ignore_ascii_case(name);
    let token = if is("am") || is("a") {
        Token::Meridiem(Meridiem::Am)
    } else if is("pm") || is("p") {
        Token::Meridiem(Meridiem::Pm)
    } else if length >= MONTH_LETTERS_MIN {
        let first = word.as_bytes()[0].to_ascii_lowercase();
        let month = MONTH_NAMES.iter().position(|name| {
            name.as_bytes().first() == Some(&first) && name.get(..length).is_some_and(is)
        })?;
        Token::Month(fits(u8::try_from(month + 1), "a year has 12 months"))
    } else {
        return None;
    };
    Some((token, length))
}

/// A date, a time, or a date and a time in either order.
pub(super) fn date_and_time(text: &str, order: DateOrder) -> Option<Entry> {
    let mut list = [NO_TOKEN; TOKEN_LIMIT];
    let count = tokens(text, &mut list)?;
    let placed = &list[..count];
    let Some(start) = time_start(placed) else {
        return date(placed, order);
    };
    let (time, end) = time_of_day(placed, start)?;
    let day = match (&placed[..start], &placed[end..]) {
        ([], []) => return Some(time),
        (date_tokens, []) | ([], date_tokens) => date(date_tokens, order)?,
        // The date stands before the time or after it, not around it.
        _ => return None,
    };
    Some(Entry {
        number: day.number + time.number,
        format: if time.format == EntryFormat::TimeFraction {
            EntryFormat::TimeFraction
        } else {
            EntryFormat::ShortDateTime
        },
    })
}

/// Where a time starts: the hour before the first `:`, or before an AM or
/// PM when the time has no `:`.
fn time_start(placed: &[Placed]) -> Option<usize> {
    let marker = placed
        .iter()
        .position(|item| matches!(item.token, Token::Colon))
        .or_else(|| {
            placed
                .iter()
                .position(|item| matches!(item.token, Token::Meridiem(_)))
        })?;
    marker.checked_sub(1)
}

/// The parts of a time: up to three numbers after the hour, the digits
/// after the seconds' point, and AM or PM.
#[derive(Default)]
struct Clock {
    parts: [Option<Digits>; 3],
    part_count: usize,
    fraction: Option<Digits>,
    meridiem: Option<Meridiem>,
}

/// The time at `start` as a fraction of a day, and the index after it.
/// `1:`, `1:30:` and `1 : 30` are times; AM or PM follows a space.
fn time_of_day(placed: &[Placed], start: usize) -> Option<(Entry, usize)> {
    let mut clock = Clock::default();
    let mut index = start;
    clock.parts[0] = Some(placed[index].number()?);
    clock.part_count = 1;
    index += 1;
    while clock.part_count < clock.parts.len()
        && matches!(placed.get(index).map(|item| item.token), Some(Token::Colon))
    {
        index += 1;
        match placed.get(index) {
            Some(item) if matches!(item.token, Token::Number) => {
                clock.parts[clock.part_count] = Some(item.digits);
                index += 1;
            }
            // Only the last part may be left out: `1:` is a time, `1::2` is text.
            Some(item) if matches!(item.token, Token::Colon) => return None,
            Some(_) | None => {}
        }
        clock.part_count += 1;
    }
    if clock.part_count > 1 && matches!(placed.get(index).map(|item| item.token), Some(Token::Dot))
    {
        clock.fraction = Some(placed.get(index + 1)?.number()?);
        index += 2;
    }
    if let Some(Placed {
        token: Token::Meridiem(meridiem),
        spaced: true,
        ..
    }) = placed.get(index)
    {
        clock.meridiem = Some(*meridiem);
        index += 1;
    }
    let time = Entry {
        number: clock.day_fraction()?,
        format: clock.format(),
    };

    Some((time, index))
}

/// The most digits of an hour, minute or whole second (`00000:00` is text).
const CLOCK_DIGITS_MAX: u8 = 4;
/// A time must be shorter than this many hours: `9999:59:59` is a time,
/// `9999:60` is text.
const CLOCK_HOURS_LIMIT: f64 = 10_000.0;
const SECONDS_PER_HOUR: f64 = 3_600.0;
const MILLISECONDS_PER_SECOND: f64 = 1_000.0;
const MILLISECONDS_PER_DAY: f64 = 86_400_000.0;

impl Clock {
    /// The time as a fraction of a day, its fraction of a second rounded
    /// to milliseconds as Excel rounds it. Two parts and a fraction are
    /// minutes and seconds (`13:30.5`).
    fn day_fraction(&self) -> Option<f64> {
        let [first, second, third] = self.parts;
        let (hours, minutes, seconds) = if self.fraction.is_some() && self.part_count == 2 {
            (None, first, second)
        } else {
            (first, second, third)
        };
        let hour = clock_part(hours)?;
        let whole_hour = match self.meridiem {
            None => hour,
            Some(_) if hour > 12.0 => return None,
            Some(meridiem) => {
                // 12 AM is midnight and 12 PM noon.
                let past_twelve = if hour >= 12.0 { 0.0 } else { hour };
                match meridiem {
                    Meridiem::Am => past_twelve,
                    Meridiem::Pm => past_twelve + 12.0,
                }
            }
        };
        let whole_seconds =
            whole_hour * SECONDS_PER_HOUR + clock_part(minutes)? * 60.0 + clock_part(seconds)?;
        if whole_seconds >= CLOCK_HOURS_LIMIT * SECONDS_PER_HOUR {
            return None;
        }
        let milliseconds = whole_seconds * MILLISECONDS_PER_SECOND
            + self.fraction.map_or(0.0, rounded_milliseconds);
        Some(milliseconds / MILLISECONDS_PER_DAY)
    }

    /// The format Excel gives a cell with this time. `9:60` is a time that
    /// no format shows as typed, so its cell stays General.
    fn format(&self) -> EntryFormat {
        let [hours, minutes, seconds] = self.parts;
        let past = |part: Option<Digits>, limit| part.is_some_and(|digits| digits.value >= limit);
        if self.fraction.is_some() {
            EntryFormat::TimeFraction
        } else if past(minutes, 60) || past(seconds, 60) {
            EntryFormat::General
        } else if self.meridiem.is_some() {
            if seconds.is_some() {
                EntryFormat::ClockTimeSeconds
            } else {
                EntryFormat::ClockTime
            }
        } else if past(hours, 24) {
            EntryFormat::LongTime
        } else if seconds.is_some() {
            EntryFormat::TimeSeconds
        } else {
            EntryFormat::Time
        }
    }
}

fn clock_part(part: Option<Digits>) -> Option<f64> {
    match part {
        None => Some(0.0),
        Some(digits) if digits.count <= CLOCK_DIGITS_MAX => Some(f64::from(digits.value)),
        Some(_) => None,
    }
}

/// The milliseconds of a fraction of a second, rounded half up.
fn rounded_milliseconds(fraction: Digits) -> f64 {
    let kept = fraction.count.min(DIGITS_KEPT);
    let scale = 10f64.powi(i32::from(kept) - 3);
    (f64::from(fraction.value) / scale).round()
}

/// A date in digits (`1/31/2024`, `2024-1-31`, `1/31`, `12/2024`) or with a
/// month name (`Jan 15, 2024`, `15-Jan-2024`, `15 Jan`, `Jan-2024`).
fn date(placed: &[Placed], order: DateOrder) -> Option<Entry> {
    if placed
        .iter()
        .any(|item| matches!(item.token, Token::Month(_)))
    {
        return named_date(placed);
    }
    match placed {
        [first, before_second, second, before_third, third]
            if before_second.separates() && before_third.separates() =>
        {
            Some(Entry {
                number: digit_date(first.number()?, second.number()?, third.number()?, order)?,
                format: EntryFormat::ShortDate,
            })
        }
        [first, separator, second] if separator.separates() => {
            two_part_date(first.number()?, second.number()?, order)
        }
        _ => None,
    }
}

/// A date of two numbers: a day of this year, or a month and a year.
fn two_part_date(first: Digits, second: Digits, order: DateOrder) -> Option<Entry> {
    if order == DateOrder::DayMonthYear {
        let day_first = month_number(second).zip(day_number(first));
        if let Some(entry) = day_first.and_then(|(month, day)| day_of_this_year(month, day)) {
            return Some(entry);
        }

        return month_of_year(month_number(first)?, second);
    }

    month_day_or_year(month_number(first)?, second)
}

/// A year of four digits (1900–9999) or of one or two: 0–29 are 2000–2029,
/// 30–99 are 1930–1999.
fn year(digits: Digits) -> Option<i64> {
    let value = i64::from(digits.value);
    match digits.count {
        1 | 2 if value < 30 => Some(2000 + value),
        1 | 2 => Some(1900 + value),
        4 if value >= 1900 => Some(value),
        _ => None,
    }
}

fn month_number(digits: Digits) -> Option<i64> {
    (digits.count <= 2 && (1..=12).contains(&digits.value)).then(|| i64::from(digits.value))
}

fn day_number(digits: Digits) -> Option<i64> {
    (digits.count <= 2).then(|| i64::from(digits.value))
}

/// Year, month and day when the year comes first in four digits, else the
/// parts in `order`.
fn digit_date(first: Digits, second: Digits, third: Digits, order: DateOrder) -> Option<f64> {
    let (year_part, month, day) = match order {
        _ if first.count == 4 => (first, second, third),
        DateOrder::MonthDayYear => (third, first, second),
        DateOrder::DayMonthYear => (third, second, first),
        DateOrder::YearMonthDay => (first, second, third),
    };

    exact_date(year(year_part)?, month_number(month)?, day_number(day)?)
}

/// A month and a number: the day in this year when it is one (`Jan 15`,
/// `2/28`), else the year, on the month's first day (`Jan-32` is January
/// 1932, `12/2024` December 2024, and `2/29` is February 2029 in a year
/// without that day).
fn month_day_or_year(month: i64, number: Digits) -> Option<Entry> {
    day_number(number)
        .and_then(|day| day_of_this_year(month, day))
        .or_else(|| month_of_year(month, number))
}

fn day_of_this_year(month: i64, day: i64) -> Option<Entry> {
    Some(Entry {
        number: exact_date(this_year()?, month, day)?,
        format: EntryFormat::DayMonth,
    })
}

fn month_of_year(month: i64, number: Digits) -> Option<Entry> {
    Some(Entry {
        number: exact_date(year(number)?, month, 1)?,
        format: EntryFormat::MonthYear,
    })
}

fn this_year() -> Option<i64> {
    excel_date_parts(host_clock_serial()).map(|parts| parts.year)
}

/// The words and numbers of a date with a month name, without the `/` and
/// `-` between them; each may stand alone between two of them, and `,`
/// only between a day and the year after it.
fn named_date(placed: &[Placed]) -> Option<Entry> {
    let mut items = [NO_TOKEN; 4];
    let mut count = 0;
    let mut separated = false;
    for (index, item) in placed.iter().enumerate() {
        if item.separates() {
            if separated || index == 0 || index + 1 == placed.len() {
                return None;
            }
            separated = true;
            continue;
        }
        *items.get_mut(count)? = *item;
        count += 1;
        separated = false;
    }
    let has_separator = count < placed.len();
    let full_date = |year_part: Placed, month: u8, day: Placed| {
        let number = exact_date(
            year(year_part.number()?)?,
            i64::from(month),
            day_number(day.number()?)?,
        )?;
        Some(Entry {
            number,
            format: EntryFormat::DayMonthYear,
        })
    };
    match items[..count] {
        [day, Placed {
            token: Token::Month(month),
            ..
        }, year_item] => full_date(year_item, month, day),
        [day, Placed {
            token: Token::Month(month),
            ..
        }] => day_of_this_year(i64::from(month), day_number(day.number()?)?),
        [Placed {
            token: Token::Month(month),
            ..
        }, day_or_year] => month_day_or_year(i64::from(month), day_or_year.number()?),
        [Placed {
            token: Token::Month(month),
            ..
        }, day, Placed {
            token: Token::Comma,
            ..
        }, year_item]
            if !has_separator && year_item.spaced =>
        {
            full_date(year_item, month, day)
        }
        _ => None,
    }
}
