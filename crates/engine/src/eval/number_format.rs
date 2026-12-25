//! Excel's decimal view of a number. Excel keeps 15 significant digits when it shows, converts or
//! rounds a number: the double nearest to `1.005` is slightly below it, but Excel rounds it to
//! `1.01`. Every rule here therefore works on those 15 decimal digits, never on a scaled binary
//! value, so ROUND, TEXT and `&` agree with what a cell shows.

use super::number_locale::Shown;
use crate::convert::{i32_from_usize, usize_from_u32};
use crate::float_text::rounded_digits;
use crate::types::FormulaError;

mod accepted;
pub(super) mod date_parts;
mod render;
mod section_choice;
mod tokens;
pub(super) use accepted::is_malformed;
pub(crate) use date_parts::date_kind;
pub(crate) use date_parts::DateKind;
use render::render;
use section_choice::{section_for, Choice};
use tokens::parse_section;

const SIGNIFICANT_DIGITS: u32 = 15;
/// In this range of decimal exponents General writes plain decimals, and scientific form otherwise.
const PLAIN_EXPONENTS: std::ops::Range<i32> = -9..15;
/// The longest number, sign aside, that [`coerced_text`] writes out in full.
const MAX_PLAIN_CHARS: usize = 20;
/// Scientific General output shows at least two exponent digits.
const MIN_EXPONENT_DIGITS: usize = 2;
/// Whole numbers below this have at most 15 digits, all in plain notation.
const PLAIN_INTEGER_LIMIT: f64 = 1e15;
const PERCENT_SCALE: f64 = 100.0;
const THOUSANDS_SCALE: f64 = 1_000.0;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Rounding {
    /// Half away from zero (ROUND, TEXT, FIXED).
    Nearest,
    /// Away from zero when any dropped digit is not zero (ROUNDUP).
    Away,
    /// Toward zero (ROUNDDOWN).
    Toward,
}

/// The value `0.d1 d2 ... dn × 10^point` of a number's magnitude, with at most
/// 15 ASCII digits, no leading or trailing zero digits, and no digits for zero.
#[derive(Clone, Debug, PartialEq)]
struct Decimal {
    negative: bool,
    digits: String,
    point: i32,
}

impl Decimal {
    fn of(number: f64) -> Self {
        let negative = number.is_sign_negative() && number != 0.0;
        if number == 0.0 {
            return Self {
                negative,
                digits: String::new(),
                point: 0,
            };
        }

        let rounded = rounded_digits(number.abs(), SIGNIFICANT_DIGITS);
        Self {
            negative,
            digits: rounded.digits.to_string(),
            point: rounded.exponent + 1,
        }
    }

    const fn is_zero(&self) -> bool {
        self.digits.is_empty()
    }

    /// A negative `places` rounds to tens, hundreds and so on.
    fn round(mut self, places: i32, rounding: Rounding) -> Self {
        let kept = self.point.saturating_add(places);
        let Ok(kept_len) = usize::try_from(kept) else {
            // Every digit is rounded off, and only a round-up keeps a unit.
            let round_up = rounding == Rounding::Away && !self.is_zero();
            self.digits = if round_up { "1".into() } else { String::new() };
            self.point = 1 - places;
            return self.normalized();
        };
        if kept_len >= self.digits.len() {
            return self;
        }

        let dropped = self.digits.split_off(kept_len);
        let round_up = match rounding {
            Rounding::Nearest => dropped.as_bytes()[0] >= b'5',
            Rounding::Away => dropped.bytes().any(|digit| digit != b'0'),
            Rounding::Toward => false,
        };
        if round_up {
            self.increment_last();
        }
        self.normalized()
    }

    /// The nines it carries through become trailing zeros and are dropped; a carry past the first
    /// digit (or into an empty kept part) starts a new leading `1`.
    fn increment_last(&mut self) {
        while self.digits.ends_with('9') {
            self.digits.pop();
        }
        if let Some(digit) = self.digits.pop() {
            self.digits.push(char::from(digit as u8 + 1))
        } else {
            self.digits.push('1');
            self.point += 1;
        }
    }

    fn normalized(mut self) -> Self {
        while self.digits.ends_with('0') {
            self.digits.pop();
        }
        if self.is_zero() {
            self.point = 0;
        }
        self
    }

    fn to_f64(&self) -> f64 {
        if self.is_zero() {
            return 0.0;
        }

        let magnitude: f64 = format!("0.{}e{}", self.digits, self.point)
            .parse()
            .unwrap_or_default();
        if self.negative {
            -magnitude
        } else {
            magnitude
        }
    }

    /// How many digits stand before the point; 0 for a number below 1.
    fn whole_length(&self) -> usize {
        usize_from_u32(self.point.max(0).unsigned_abs())
    }

    fn integer_digits(&self) -> String {
        let point = self.whole_length();
        let kept = point.min(self.digits.len());
        let mut text = String::with_capacity(point);
        text.push_str(&self.digits[..kept]);
        push_zeros(&mut text, point - kept);
        text
    }

    const fn plain_length(&self) -> usize {
        let digit_count = self.digits.len();
        let point = usize_from_u32(self.point.unsigned_abs());
        if self.point <= 0 {
            "0.".len() + point + digit_count
        } else if digit_count > point {
            digit_count + ".".len()
        } else {
            point
        }
    }

    fn fraction_digits(&self) -> String {
        let whole = self.whole_length().min(self.digits.len());
        let mut text = String::new();
        push_zeros(&mut text, usize_from_u32(self.point.min(0).unsigned_abs()));
        text.push_str(&self.digits[whole..]);
        text
    }
}

fn push_zeros(text: &mut String, count: usize) {
    text.extend(std::iter::repeat_n('0', count));
}

const EXACT_POWERS_OF_TEN: [f64; 23] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16,
    1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
];
const EXACT_INTEGER_LIMIT: u64 = 1 << f64::MANTISSA_DIGITS;

/// Rounds as ROUND, ROUNDUP and ROUNDDOWN do. `places` may be negative.
pub(crate) fn round_decimal(number: f64, places: i32, rounding: Rounding) -> f64 {
    if !number.is_finite() {
        return number;
    }
    // Excel has no negative zero; the decimal path gives +0 as well.
    if number == 0.0 {
        return 0.0;
    }
    let (digits, last_place) = digit_integer(number.abs());
    let (mantissa, exponent) = round_digit_integer(digits, last_place, places, rounding);
    exact_value(mantissa, exponent).map_or_else(
        || Decimal::of(number).round(places, rounding).to_f64(),
        |magnitude| with_sign(magnitude, number),
    )
}

pub(crate) fn significant(number: f64) -> f64 {
    if !number.is_finite() {
        return number;
    }
    if number == 0.0 {
        return 0.0;
    }
    let (digits, last_place) = digit_integer(number.abs());
    exact_value(digits, last_place).map_or_else(
        || Decimal::of(number).to_f64(),
        |magnitude| with_sign(magnitude, number),
    )
}

/// The range of doubles with the same 15 significant digits.
pub(super) fn significant_bounds(magnitude: f64) -> (f64, f64) {
    if magnitude == 0.0 {
        return (0.0, 0.0);
    }

    let rounded = rounded_digits(magnitude, SIGNIFICANT_DIGITS);
    let center = significant(magnitude);
    if center.is_infinite() {
        return (magnitude, f64::MAX);
    }

    // Just below a power of ten the last digit is worth a tenth.
    // The power in two halves, because `powi` gives 0 for one below 1e-308.
    let half_power = rounded.exponent.div_euclid(2);
    let half_above =
        0.5 * 10.0f64.powi(half_power) * 10.0f64.powi(rounded.exponent - half_power - 14);
    let half_below = if rounded.digits == 1 {
        half_above * 0.1
    } else {
        half_above
    };
    // A bound's nearest double may lie one step past it.
    let low = center - half_below;
    let high = center + half_above;
    (
        if significant(low) == center {
            low
        } else {
            low.next_up()
        },
        if significant(high) == center {
            high
        } else {
            high.next_down()
        },
    )
}

/// `digits × 10^last_place`, the integer form of [`Decimal::of`]; `magnitude` is positive and
/// finite.
fn digit_integer(magnitude: f64) -> (u64, i32) {
    let rounded = rounded_digits(magnitude, SIGNIFICANT_DIGITS);
    let count = rounded.digits.ilog10() as i32 + 1;
    (rounded.digits, rounded.exponent + 1 - count)
}

/// Rounds as [`Decimal::round`] does. The result is `mantissa × 10^exponent`.
fn round_digit_integer(
    digits: u64,
    last_place: i32,
    places: i32,
    rounding: Rounding,
) -> (u64, i32) {
    let kept_place = places.saturating_neg();
    let dropped = kept_place.saturating_sub(last_place);
    if dropped <= 0 {
        return (digits, last_place);
    }
    // A unit above ten times `digits`, or past 64 bits, leaves every digit below the kept place,
    // and only a round-up keeps a unit there.
    let dropped_unit = u32::try_from(dropped)
        .ok()
        .and_then(|count| 10u64.checked_pow(count));
    let Some(unit) = dropped_unit.filter(|&unit| unit <= digits.saturating_mul(10)) else {
        return (u64::from(rounding == Rounding::Away), kept_place);
    };
    let kept = digits.div_euclid(unit);
    let rest = digits % unit;
    let round_up = match rounding {
        Rounding::Nearest => rest >= unit.div_euclid(2),
        Rounding::Away => rest != 0,
        Rounding::Toward => false,
    };
    (kept + u64::from(round_up), kept_place)
}

/// `mantissa × 10^exponent` when both factors are exact doubles: one
/// multiplication or division then rounds once, to the same double that
/// parsing the decimal text gives.
fn exact_value(mantissa: u64, exponent: i32) -> Option<f64> {
    if mantissa >= EXACT_INTEGER_LIMIT {
        return None;
    }
    let power = *EXACT_POWERS_OF_TEN.get(exponent.unsigned_abs() as usize)?;
    let integer = mantissa as f64;
    Some(if exponent < 0 {
        integer / power
    } else {
        integer * power
    })
}

const fn with_sign(magnitude: f64, number: f64) -> f64 {
    if number < 0.0 && magnitude != 0.0 {
        -magnitude
    } else {
        magnitude
    }
}

/// General writes scientific notation outside [`PLAIN_EXPONENTS`].
pub(super) fn general_text(number: f64) -> String {
    if let Some(integer) = small_integer_text(number) {
        return integer;
    }
    let decimal = Decimal::of(number);
    if decimal.is_zero() {
        return "0".into();
    }

    let mut text = String::new();
    if decimal.negative {
        text.push('-');
    }
    let exponent = decimal.point - 1;
    if PLAIN_EXPONENTS.contains(&exponent) {
        push_plain(&decimal, &mut text);
    } else {
        push_scientific(&decimal, exponent, &mut text);
    }
    text
}

/// The text `&` and the text functions give a number: 15 significant digits,
/// written out when that takes at most [`MAX_PLAIN_CHARS`] characters, sign
/// aside, as 0.00000000015 and 99999999999999900000 are, and in scientific
/// notation otherwise, as 1E+20 and 1.23456789012345E-05 are.
pub(super) fn coerced_text(number: f64) -> String {
    if let Some(integer) = small_integer_text(number) {
        return integer;
    }
    let decimal = Decimal::of(number);
    if decimal.is_zero() {
        return "0".into();
    }

    let mut text = String::new();
    if decimal.negative {
        text.push('-');
    }
    if decimal.plain_length() <= MAX_PLAIN_CHARS {
        push_plain(&decimal, &mut text);
    } else {
        push_scientific(&decimal, decimal.point - 1, &mut text);
    }
    text
}

/// Both General forms write a small whole number as its digits.
fn small_integer_text(number: f64) -> Option<String> {
    (number.fract() == 0.0 && number.abs() < PLAIN_INTEGER_LIMIT)
        .then(|| (number as i64).to_string())
}

fn push_plain(decimal: &Decimal, text: &mut String) {
    let integer = decimal.integer_digits();
    let fraction = decimal.fraction_digits();
    text.push_str(if integer.is_empty() { "0" } else { &integer });
    if !fraction.is_empty() {
        text.push('.');
        text.push_str(&fraction);
    }
}

fn push_scientific(decimal: &Decimal, exponent: i32, text: &mut String) {
    let (first, rest) = decimal.digits.split_at(1);
    text.push_str(first);
    if !rest.is_empty() {
        text.push('.');
        text.push_str(rest);
    }
    text.push('E');
    text.push(if exponent < 0 { '-' } else { '+' });
    push_exponent_digits(exponent, MIN_EXPONENT_DIGITS, text);
}

fn push_exponent_digits(exponent: i32, width: usize, text: &mut String) {
    let digits = exponent.unsigned_abs().to_string();
    push_zeros(text, width.saturating_sub(digits.len()));
    text.push_str(&digits);
}

const MAX_SECTIONS: usize = 4;

/// The bytes of a format code outside quotes and escapes, with their places. Every mark of a code
/// is ASCII, so no part of a longer character passes for one.
pub(super) fn code_bytes(code: &[u8]) -> impl Iterator<Item = (usize, u8)> + '_ {
    let mut quoted = false;
    let mut escaped = false;
    code.iter().copied().enumerate().filter(move |&(_, byte)| {
        let is_code = !quoted && !escaped && byte != b'"';
        match byte {
            _ if escaped => escaped = false,
            b'"' => quoted = !quoted,
            b'\\' => escaped = !quoted,
            _ => {}
        }
        is_code
    })
}

/// Splits at the `;` outside quotes and escapes; sections past the fourth are ignored. An array,
/// not a `Vec`, because TEXT splits its code for every value it formats.
fn sections(code: &str) -> ([&str; MAX_SECTIONS], usize) {
    let mut parts = [""; MAX_SECTIONS];
    let mut count = 0;
    let mut start = 0;
    for (index, _) in code_bytes(code.as_bytes()).filter(|&(_, byte)| byte == b';') {
        parts[count] = &code[start..index];
        count += 1;
        if count == MAX_SECTIONS {
            return (parts, count);
        }
        start = index + 1;
    }
    parts[count] = &code[start..];
    (parts, count + 1)
}

/// `e` is the year, `b` the Buddhist one and `g` the era.
const fn is_date_letter(ch: char) -> bool {
    matches!(
        ch,
        'd' | 'D' | 'm' | 'M' | 'y' | 'Y' | 'h' | 'H' | 's' | 'S' | 'e' | 'b' | 'g' | 'G'
    )
}

/// Writes the number in US English, as TEXT does; `None` when the code cannot be read. A percent
/// code that takes the number past the largest double is `#VALUE!`, as Microsoft 365 Excel shows
/// for TEXT.
pub(super) fn format_number(number: f64, code: &str) -> Result<Option<String>, FormulaError> {
    format_number_shown(number, code, Shown::default())
}

/// A negative number that its section rounds to zero is shown as one just above zero, which another
/// section may take: -0.4 with `0"a";[>=100]0"b";0"c"` is `0a`.
fn format_number_shown(
    number: f64,
    code: &str,
    shown: Shown<'_>,
) -> Result<Option<String>, FormulaError> {
    const ABOVE_ZERO: f64 = 1e-300;
    let (part, value) = match section_for(number, code) {
        Choice::Section(part, value) => (part, value),
        Choice::General => return Ok(Some(shown_general(number, shown))),
        Choice::Nothing => return Err(FormulaError::Value),
    };
    let Some(section) = parse_section(part) else {
        return super::date::format_date_serial(value, number < 0.0, shown.date_code(part), shown);
    };

    render(&section, value, shown)?.map_or_else(
        || format_number_shown(ABOVE_ZERO, code, shown),
        |text| Ok(Some(text)),
    )
}

/// The color number, 1 to 56, as in `[Red]` or `[Color 10]`; 0 without one.
pub(crate) fn section_color(number: f64, code: &str) -> u8 {
    const NAMES: [&str; 8] = [
        "Black", "White", "Red", "Green", "Blue", "Yellow", "Magenta", "Cyan",
    ];
    const LAST_COLOR: u8 = 56;

    if !code.contains('[') {
        return 0;
    }

    let Choice::Section(part, _) = section_for(number, code) else {
        return 0;
    };
    let mut rest = part;
    while let Some((_, after)) = rest.split_once('[') {
        let Some((inside, next)) = after.split_once(']') else {
            return 0;
        };
        if let Some(index) = NAMES
            .iter()
            .position(|name| inside.eq_ignore_ascii_case(name))
        {
            return index as u8 + 1;
        }

        let numbered = inside
            .get(..5)
            .filter(|word| word.eq_ignore_ascii_case("Color"))
            .and_then(|_| inside[5..].trim().parse().ok())
            .filter(|number| (1..=LAST_COLOR).contains(number));
        if let Some(color) = numbered {
            return color;
        }
        rest = next;
    }

    0
}

/// The text section is the fourth, or the last one when it holds `@`.
pub(crate) fn format_text(text: &str, code: &str) -> String {
    let (parts, count) = sections(code);
    let section = parts[count - 1];
    let shows_text = has_text_placeholder(section);
    if (count < MAX_SECTIONS && !shows_text) || section.eq_ignore_ascii_case("General") {
        return text.into();
    }

    let mut shown = String::with_capacity(section.len() + text.len());
    let mut chars = section.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '@' => shown.push_str(text),
            '"' => {
                let quoted = chars.as_str();
                let (inside, rest) = quoted.split_once('"').unwrap_or((quoted, ""));
                shown.push_str(inside);
                chars = rest.chars();
            }
            '\\' => {
                if let Some(next) = chars.next() {
                    shown.push(next);
                }
            }
            '_' => {
                chars.next();
                shown.push(' ');
            }
            '*' => {
                chars.next();
            }
            '[' => {
                chars.any(|next| next == ']');
            }
            _ => shown.push(ch),
        }
    }
    shown
}

/// Excel's standard column holds 11 characters of a General number.
const GENERAL_WIDTH: usize = 11;

/// What a cell shows for a number: `General` in a column of standard width, and `#`, which fills
/// the cell, for a date that Excel can't show.
pub(super) fn cell_number_text(number: f64, code: &str, shown: Shown<'_>) -> String {
    match format_number_shown(number, code, shown) {
        Ok(text) => text.unwrap_or_else(|| shown_general(number, shown)),
        Err(_) => "#".into(),
    }
}

fn shown_general(number: f64, shown: Shown<'_>) -> String {
    let text = general_in_places(number, GENERAL_WIDTH).unwrap_or_default();

    text.replacen('.', shown.decimal(), 1)
}

/// A number below 0.0001 in full, when all its digits fit: `0.000015`, but
/// `1.23457E-05`.
fn exact_small_text(decimal: &Decimal, places: usize) -> Option<String> {
    const LARGEST_POINT: i32 = -4;
    let is_small = (-(GENERAL_WIDTH as i32)..=LARGEST_POINT).contains(&decimal.point);
    if !is_small {
        return None;
    }

    let mut text = String::new();
    push_plain(decimal, &mut text);
    let fits = text.len() <= places;
    if decimal.negative {
        text.insert(0, '-');
    }

    fits.then_some(text)
}

/// A number as `General` shows it where `places` characters fit, the minus sign not counted; `None`
/// when no form fits, where Excel shows `####`. Excel counts characters and does not measure the
/// text: a decimal point takes a digit's place.
pub(super) fn general_in_places(number: f64, places: usize) -> Option<String> {
    /// The shortest scientific number, `1E+06`. In less room Excel rounds
    /// every number below 1 to a whole one.
    const SCIENTIFIC_PLACES: usize = 5;

    let decimal = Decimal::of(number);
    if decimal.is_zero() {
        return Some("0".into());
    }

    if let Some(text) = exact_small_text(&decimal, places) {
        return Some(text);
    }

    let can_be_scientific = places >= SCIENTIFIC_PLACES;
    let exponent = decimal.point - 1;
    let columns = i32_from_usize(places);
    let is_plain = exponent < columns && (exponent >= -4 || !can_be_scientific);
    let plain = is_plain.then(|| {
        let decimals = (columns - exponent.max(0) - 2).max(0);
        let mut text = String::new();
        push_plain(
            &decimal.clone().round(decimals, Rounding::Nearest),
            &mut text,
        );
        text
    });
    let text = plain
        .filter(|text| text.len() <= places && (text != "0" || !can_be_scientific))
        .or_else(|| general_scientific(&decimal, places))?;
    Some(if decimal.negative {
        format!("-{text}")
    } else {
        text
    })
}

/// Writes up to 5 decimals and at least two digits of exponent (`1.23457E+11`).
fn general_scientific(decimal: &Decimal, width: usize) -> Option<String> {
    (0..=width.saturating_sub(6).min(5))
        .rev()
        .find_map(|places| {
            let rounded = Decimal {
                negative: false,
                point: 1,
                ..decimal.clone()
            }
            .round(places as i32, Rounding::Nearest);
            // Rounding can carry into a second integer digit, as 9.99 to 10.
            let exponent = decimal.point - 1 + rounded.point - 1;
            let mut text = String::new();
            push_scientific(
                &Decimal {
                    point: 1,
                    ..rounded
                },
                exponent,
                &mut text,
            );
            (text.len() <= width).then_some(text)
        })
}

/// The digits of a whole number, 15 of them and then zeros.
pub(super) fn whole_text(number: f64) -> String {
    Decimal::of(number).integer_digits()
}

fn has_text_placeholder(section: &str) -> bool {
    code_bytes(section.as_bytes()).any(|(_, byte)| byte == b'@')
}

/// Excel shows no numerator from here on.
const NUMERATOR_LIMIT: f64 = i32::MAX as f64;

/// The last convergent of `value`'s continued fraction within the bound, computed in doubles. Excel
/// takes no semiconvergent, so `0.14159265` with `??/??` is 1/7, not the closer 14/99 (Excel 16.0).
/// It stops before a numerator past its limit, unless that is the first one.
fn excel_fraction(value: f64, max_denominator: u32) -> (f64, f64) {
    let max = f64::from(max_denominator);
    let (mut p0, mut q0, mut p1, mut q1) = (0.0, 1.0, 1.0, 0.0);
    let mut rest = value;
    loop {
        let term = rest.floor();
        let (next_p, next_q) = (term * p1 + p0, term * q1 + q0);
        if next_q > max || (q1 > 0.0 && next_p >= NUMERATOR_LIMIT) {
            return (p1, q1);
        }
        (p0, q0, p1, q1) = (p1, q1, next_p, next_q);
        if rest == term {
            return (p1, q1);
        }
        rest = 1.0 / (rest - term);
    }
}

#[cfg(test)]
mod tests {
    use super::{round_decimal, significant, Decimal, Rounding};

    const SEED: u64 = 0x9e37_79b9_7f4a_7c15;
    /// Random numbers of each kind. With the edge numbers, every place and
    /// every rounding, the test checks about 30,000 cases, about a second in
    /// a debug build.
    const RANDOM_NUMBERS_PER_KIND: usize = 40;
    /// From far left to far right of the 15 significant digits.
    const PLACES: std::ops::RangeInclusive<i32> = -25..=25;
    /// The limits ROUND accepts, and places beyond every digit of a double.
    const EXTREME_PLACES: [i32; 4] = [-308, 308, -400, 400];
    const ROUNDINGS: [(&str, Rounding); 3] = [
        ("nearest", Rounding::Nearest),
        ("away", Rounding::Away),
        ("toward", Rounding::Toward),
    ];
    /// Decimal scales of everyday numbers, and of every finite magnitude
    /// from subnormal to near `f64::MAX`.
    const NARROW_SCALES: std::ops::RangeInclusive<i32> = -20..=8;
    const WIDE_SCALES: std::ops::RangeInclusive<i32> = -340..=290;
    const MAX_DIGITS: u32 = 17;

    /// The decimal text path that the integer path stands in for, from the
    /// number's digits (`None` when it is not finite).
    fn text_path_round(
        decimal: Option<&Decimal>,
        number: f64,
        places: i32,
        rounding: Rounding,
    ) -> f64 {
        decimal.map_or(number, |digits| {
            digits.clone().round(places, rounding).to_f64()
        })
    }

    /// Halfway decimals, carries, the limits of exact doubles and of exact
    /// powers of ten, huge, tiny and subnormal magnitudes, zeros and
    /// numbers that are not finite.
    fn edge_numbers() -> Vec<f64> {
        let exact_integer_limit = 2f64.powi(53);
        let positive = [
            0.5,
            1.5,
            2.5,
            0.125,
            0.015,
            1.005,
            2.675,
            9.995,
            999.995,
            0.1 + 0.2,
            1.0 / 3.0,
            99_999_999_999_999.5,
            999_999_999_999_999.0,
            exact_integer_limit - 1.0,
            exact_integer_limit,
            exact_integer_limit + 2.0,
            1e22,
            1e22 * 10.0,
            1.234_567_890_123_45 * 1e22,
            1e-22,
            1e-23,
            1e300,
            f64::MAX,
            1e-300,
            f64::MIN_POSITIVE,
            f64::MIN_POSITIVE / 3.0,
            f64::from_bits(1),
        ];
        let mut numbers: Vec<f64> = positive
            .iter()
            .flat_map(|&number| [number, -number])
            .collect();
        numbers.extend([0.0, -0.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY]);
        numbers
    }

    /// A deterministic xorshift generator, so a failure reproduces.
    struct Random(u64);

    impl Random {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        /// Any finite double: random sign, exponent and mantissa bits.
        fn finite_bits(&mut self) -> f64 {
            let mut number = f64::from_bits(self.next());
            while !number.is_finite() {
                number = f64::from_bits(self.next());
            }
            number
        }

        /// Up to 17 random digits at a random scale and sign, sometimes
        /// ending in a 5 to land on a halfway case.
        fn decimal(&mut self, scales: std::ops::RangeInclusive<i32>) -> f64 {
            let digit_count = 1 + (self.next() % u64::from(MAX_DIGITS)) as u32;
            let mut digits = self.next() % 10u64.pow(digit_count);
            if self.next().is_multiple_of(3) {
                digits = digits.div_euclid(10) * 10 + 5;
            }
            let scale_count = scales.end().abs_diff(*scales.start()) + 1;
            let scale = scales.start() + (self.next() % u64::from(scale_count)) as i32;
            // Two steps, so a tiny scale does not underflow before the digits apply.
            let half_scale = scale.div_euclid(2);
            let magnitude = digits as f64 * 10f64.powi(half_scale) * 10f64.powi(scale - half_scale);
            if self.next().is_multiple_of(2) {
                -magnitude
            } else {
                magnitude
            }
        }
    }

    fn numbers() -> Vec<f64> {
        let mut random = Random(SEED);
        let mut numbers = edge_numbers();
        for _ in 0..RANDOM_NUMBERS_PER_KIND {
            numbers.push(random.finite_bits());
            numbers.push(random.decimal(NARROW_SCALES));
            numbers.push(random.decimal(WIDE_SCALES));
        }
        numbers
    }

    #[test]
    fn integer_rounding_gives_the_bits_of_the_decimal_text_path() {
        let places: Vec<i32> = PLACES.chain(EXTREME_PLACES).collect();
        for number in numbers() {
            let decimal = number.is_finite().then(|| Decimal::of(number));
            let shown = decimal.as_ref().map_or(number, Decimal::to_f64);
            assert_eq!(
                significant(number).to_bits(),
                shown.to_bits(),
                "significant({number:e})"
            );
            let cases = places.iter().flat_map(|&place| {
                ROUNDINGS
                    .into_iter()
                    .map(move |(name, rounding)| (place, name, rounding))
            });
            for (place, name, rounding) in cases {
                assert_eq!(
                    round_decimal(number, place, rounding).to_bits(),
                    text_path_round(decimal.as_ref(), number, place, rounding).to_bits(),
                    "round {name} ({number:e}, {place})"
                );
            }
        }
    }
}
