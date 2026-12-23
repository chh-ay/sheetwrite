//! Excel's decimal view of a number: rounding at a decimal place, the General
//! text form, and the number format codes that TEXT applies.
//!
//! Excel keeps 15 significant digits when it shows, converts or rounds a
//! number. The double nearest to `1.005` is slightly below it, but Excel sees
//! the decimal `1.005` and rounds it to `1.01`. Every rule here therefore
//! starts from those 15 decimal digits and works on the digits, never on a
//! scaled binary value, so ROUND, TEXT and `&` agree with what a cell shows.

use super::number_locale::Shown;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::float_text::rounded_digits;
use crate::types::FormulaError;

mod accepted;
mod section_choice;
pub(super) use accepted::is_malformed;
use section_choice::{section_for, Choice};

/// Significant decimal digits that Excel keeps for a number.
const SIGNIFICANT_DIGITS: u32 = 15;
/// General writes a number in plain decimal form when its decimal exponent is
/// in this range, and in scientific form otherwise (`1E+15`, `1E-10`).
const PLAIN_EXPONENTS: std::ops::Range<i32> = -9..15;
/// The longest number, sign aside, that [`coerced_text`] writes out in full.
const MAX_PLAIN_CHARS: usize = 20;
/// Scientific General output shows at least two exponent digits.
const MIN_EXPONENT_DIGITS: usize = 2;
/// Whole numbers below this have at most 15 digits, all significant and
/// all in plain notation, so General writes them as integers.
const PLAIN_INTEGER_LIMIT: f64 = 1e15;
const GROUP_SIZE: usize = 3;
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
    /// The 15 significant digits of a finite number.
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

    /// Keeps `places` digits after the decimal point; a negative `places`
    /// rounds to tens, hundreds and so on.
    fn round(mut self, places: i32, rounding: Rounding) -> Self {
        let kept = self.point.saturating_add(places);
        let Ok(kept_len) = usize::try_from(kept) else {
            // Every digit is below the kept place; only a round-up keeps a unit there.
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

    /// Adds one unit at the last kept place. The nines it carries through
    /// become trailing zeros and are dropped; a carry past the first digit
    /// (or into an empty kept part) starts a new leading `1`.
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

        // Decimal digits and an exponent always parse, so the default never shows.
        let magnitude: f64 = format!("0.{}e{}", self.digits, self.point)
            .parse()
            .unwrap_or_default();
        if self.negative {
            -magnitude
        } else {
            magnitude
        }
    }

    /// The digits before the decimal point, without leading zeros.
    fn integer_digits(&self) -> String {
        let point = usize::try_from(self.point).unwrap_or_default();
        let kept = point.min(self.digits.len());
        let mut text = String::with_capacity(point);
        text.push_str(&self.digits[..kept]);
        push_zeros(&mut text, point - kept);
        text
    }

    /// The length of [`push_plain`]'s text, without building it.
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

    /// The digits after the decimal point, without trailing zeros.
    fn fraction_digits(&self) -> String {
        let point = usize::try_from(self.point).unwrap_or_default();
        let mut text = String::new();
        push_zeros(&mut text, self.point.min(0).unsigned_abs() as usize);
        text.push_str(self.digits.get(point..).unwrap_or_default());
        text
    }
}

fn push_zeros(text: &mut String, count: usize) {
    text.extend(std::iter::repeat_n('0', count));
}

/// Powers of ten that a double holds exactly.
const EXACT_POWERS_OF_TEN: [f64; 23] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16,
    1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
];
/// Integers below this are exact doubles.
const EXACT_INTEGER_LIMIT: u64 = 1 << f64::MANTISSA_DIGITS;

/// `number` rounded at a decimal place the way ROUND, ROUNDUP and ROUNDDOWN
/// do. `places` may be negative.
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

/// `number` with at most 15 significant digits, the value Excel shows.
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

/// The range of doubles with the 15 significant digits of `magnitude`.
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

/// The 15 significant digits of `magnitude` (positive, finite) as
/// `digits × 10^last_place`, the integer form of [`Decimal::of`].
fn digit_integer(magnitude: f64) -> (u64, i32) {
    let rounded = rounded_digits(magnitude, SIGNIFICANT_DIGITS);
    let count = rounded.digits.ilog10() as i32 + 1;
    (rounded.digits, rounded.exponent + 1 - count)
}

/// `digits × 10^last_place` rounded at `places` decimals as [`Decimal::round`]
/// does, as `mantissa × 10^exponent`.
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
    // `digits` has at most 15 digits: a unit above ten times them (or past
    // 64 bits) leaves every digit below the kept place, and only a round-up
    // keeps a unit there.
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

/// `magnitude` with the sign of `number`; a zero result stays positive.
const fn with_sign(magnitude: f64, number: f64) -> f64 {
    if number < 0.0 && magnitude != 0.0 {
        -magnitude
    } else {
        magnitude
    }
}

/// The General text form that `&`, CONCAT and other text functions give a
/// number: 15 significant digits, in scientific notation outside
/// [`PLAIN_EXPONENTS`].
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

/// A whole number below [`PLAIN_INTEGER_LIMIT`], which both General forms
/// write as its digits.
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

/// The exponent's magnitude with leading zeros up to `width` digits.
fn push_exponent_digits(exponent: i32, width: usize, text: &mut String) {
    let digits = exponent.unsigned_abs().to_string();
    push_zeros(text, width.saturating_sub(digits.len()));
    text.push_str(&digits);
}

/// One element of a number format section; literal text borrows from the
/// format code.
#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(
        variant_size_differences,
        reason = "24 bytes on 64-bit hosts only; boxing the literal would allocate per token of every format"
    )
)]
#[derive(Clone, Debug, PartialEq)]
enum Token<'a> {
    Literal(&'a str),
    /// `0` always shows a digit, `#` only a significant one, `?` a space for
    /// an insignificant one.
    Digit(char),
    Point,
    Percent,
    /// `E+` writes the exponent sign always, `E-` only when negative.
    Exponent {
        always_signed: bool,
    },
    General,
}

/// A parsed number format section and the scaling it implies.
#[derive(Debug, Default)]
struct Section<'a> {
    tokens: Vec<Token<'a>>,
    grouped: bool,
    thousands_scale: i32,
}

/// Excel reads at most four sections: positive, negative, zero and text.
const MAX_SECTIONS: usize = 4;

/// Splits a format code into its sections at the `;` outside quotes and
/// escapes, and counts them; sections past the fourth are ignored. An array,
/// not a `Vec`, because TEXT splits its code for every value it formats.
fn sections(code: &str) -> ([&str; MAX_SECTIONS], usize) {
    let mut parts = [""; MAX_SECTIONS];
    let mut count = 0;
    let mut start = 0;
    let mut quoted = false;
    let mut escaped = false;
    for (index, ch) in code.char_indices() {
        match ch {
            _ if escaped => escaped = false,
            '\\' if !quoted => escaped = true,
            '"' => quoted = !quoted,
            ';' if !quoted => {
                parts[count] = &code[start..index];
                count += 1;
                if count == MAX_SECTIONS {
                    return (parts, count);
                }
                start = index + 1;
            }
            _ => {}
        }
    }
    parts[count] = &code[start..];
    (parts, count + 1)
}

/// Letters that make a code a date or time format, which
/// [`super::date::format_date_serial`] reads. `e` is the year.
const fn is_date_letter(ch: char) -> bool {
    matches!(ch.to_ascii_lowercase(), 'd' | 'm' | 'y' | 'h' | 's') || ch == 'e'
}

fn char_at(code: &str, index: usize, ch: char) -> &str {
    &code[index..index + ch.len_utf8()]
}

fn parse_section(code: &str) -> Option<Section<'_>> {
    const GENERAL_REST: &str = "eneral";
    let mut section = Section::default();
    let mut chars = code.char_indices().peekable();
    while let Some((index, ch)) = chars.next() {
        let token = match ch {
            '0' | '#' | '?' => Token::Digit(ch),
            '.' => Token::Point,
            '%' => Token::Percent,
            ',' => {
                section.tokens.push(Token::Literal(","));
                continue;
            }
            '"' => {
                let start = index + 1;
                let end = chars
                    .by_ref()
                    .find(|&(_, next)| next == '"')
                    .map_or(code.len(), |(end, _)| end);
                Token::Literal(&code[start..end])
            }
            '\\' => {
                let (next_index, next) = chars.next()?;
                Token::Literal(char_at(code, next_index, next))
            }
            '_' => {
                chars.next();
                Token::Literal(" ")
            }
            '*' => {
                chars.next();
                continue;
            }
            // Colors and conditions change no characters; a currency tag
            // (`[$€-407]`, `[$CHF]`) writes its symbol.
            '[' => {
                let end = chars
                    .by_ref()
                    .find(|&(_, next)| next == ']')
                    .map_or(code.len(), |(end, _)| end);
                let inside = &code[index + 1..end];
                if super::date::is_elapsed_unit(inside) {
                    return None;
                }

                let symbol = bracket_symbol(inside);
                if symbol.is_empty() {
                    continue;
                }
                Token::Literal(symbol)
            }
            'E' | 'e' if matches!(chars.peek(), Some((_, '+' | '-'))) => Token::Exponent {
                always_signed: chars.next().map(|(_, sign)| sign) == Some('+'),
            },
            'G' | 'g' => {
                let rest = code.get(index + 1..index + 1 + GENERAL_REST.len())?;
                if !rest.eq_ignore_ascii_case(GENERAL_REST) {
                    return None;
                }
                chars.nth(GENERAL_REST.len() - 1);
                Token::General
            }
            _ if is_date_letter(ch) => return None,
            _ => Token::Literal(char_at(code, index, ch)),
        };
        section.tokens.push(token);
    }
    resolve_commas(&mut section);
    Some(section)
}

/// The symbol of a bracketed currency or locale tag: `€` in `[$€-407]`,
/// `CHF` in `[$CHF]`; empty for a locale tag alone (`[$-407]`) and for any
/// other bracket (a color or a condition).
fn bracket_symbol(content: &str) -> &str {
    let Some(tag) = content.strip_prefix('$') else {
        return "";
    };
    tag.split_once('-').map_or(tag, |(symbol, _)| symbol)
}

/// A comma between integer digit placeholders groups thousands. Commas
/// right after the last integer placeholder, or right after the last
/// placeholder of all (`#,##0.0,,`), divide the value by 1,000 each. Other
/// commas are literal text.
fn resolve_commas(section: &mut Section<'_>) {
    let is_digit = |token: &Token<'_>| matches!(token, Token::Digit(_));
    let integer_end = section
        .tokens
        .iter()
        .position(|token| matches!(token, Token::Point | Token::Exponent { .. }))
        .unwrap_or(section.tokens.len());
    let first_digit_at = section.tokens[..integer_end].iter().position(is_digit);
    let last_integer_at = section.tokens[..integer_end].iter().rposition(is_digit);
    let last_digit_at = section.tokens.iter().rposition(is_digit);
    let (Some(first_digit), Some(last_integer), Some(last_digit)) =
        (first_digit_at, last_integer_at, last_digit_at)
    else {
        return;
    };
    let commas_after = |at: usize| {
        at + 1
            + section.tokens[at + 1..]
                .iter()
                .take_while(|token| **token == Token::Literal(","))
                .count()
    };
    let (integer_scale_end, last_scale_end) =
        (commas_after(last_integer), commas_after(last_digit));

    let mut index = 0;
    section.tokens.retain(|token| {
        let position = index;
        index += 1;
        if *token != Token::Literal(",") {
            return true;
        }
        if position > first_digit && position < last_integer {
            section.grouped = true;
            return false;
        }
        // A comma between decimal placeholders writes nothing (`#.##0,00` has five decimals).
        if position > integer_end && position < last_digit {
            return false;
        }
        if (position > last_integer && position < integer_scale_end)
            || (position > last_digit && position < last_scale_end)
        {
            section.thousands_scale += 1;
            return false;
        }
        true
    });
}

/// Formats a number with an Excel number format code, date and time codes
/// included, in US English as TEXT does, or `None` when the code cannot be
/// read. A percent code that takes the number past the largest double is
/// `#VALUE!`, as Microsoft 365 Excel shows for TEXT (Excel check
/// text-percent-overflow).
pub(super) fn format_number(number: f64, code: &str) -> Result<Option<String>, FormulaError> {
    format_number_shown(number, code, Shown::default())
}

/// [`format_number`] with the separators and names of `shown`. A negative
/// number that its section rounds to zero is shown as one just above zero,
/// which another section may take: -0.4 with `0"a";[>=100]0"b";0"c"` is `0a`.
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
    if let Some(fraction) = Fraction::parse(part) {
        return fraction
            .render(value, shown.group())
            .map(Some)
            .ok_or(FormulaError::Value);
    }
    let Some(section) = parse_section(part) else {
        return super::date::format_date_serial(value, number < 0.0, shown.date_code(part), shown);
    };

    render(&section, value, shown)?.map_or_else(
        || format_number_shown(ABOVE_ZERO, code, shown),
        |text| Ok(Some(text)),
    )
}

/// The color number, 1 to 56, that the section showing `number` has in
/// brackets, as in `[Red]` or `[Color 10]`; 0 without one.
pub(crate) fn section_color(number: f64, code: &str) -> u8 {
    const NAMES: [&str; 8] = [
        "Black", "White", "Red", "Green", "Blue", "Yellow", "Magenta", "Cyan",
    ];
    const LAST_COLOR: u8 = 56;

    // A fast byte search first: most codes have no brackets.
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
                let end = quoted.find('"').unwrap_or(quoted.len());
                shown.push_str(&quoted[..end]);
                chars = quoted.get(end + 1..).unwrap_or_default().chars();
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

/// The text a cell shows for `number` with `code`, as the grid's
/// `formatNumber` writes it: General in a standard-width cell, and a date
/// Excel cannot show as `#`, which fills the cell.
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

/// A number as `General` shows it where `places` characters fit, the minus
/// sign not counted: rounded to the digits that fit, in scientific notation
/// when the whole part does not fit or the number is below 0.0001; `None`
/// when no form fits, where Excel shows `####`. Excel counts characters and
/// does not measure the text: a decimal point takes a digit's place.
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
    let columns = i32::try_from(places).unwrap_or(i32::MAX);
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

/// `decimal` in General's scientific notation in at most `width` characters:
/// up to 5 decimals and a two-digit exponent at least (`1.23457E+11`).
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

/// Whether a section holds `@`, the text placeholder, outside quotes and escapes.
fn has_text_placeholder(section: &str) -> bool {
    let mut quoted = false;
    let mut escaped = false;
    section.chars().any(|ch| {
        let text = !quoted && !escaped && ch == '@';
        match ch {
            _ if escaped => escaped = false,
            '\\' if !quoted => escaped = true,
            '"' => quoted = !quoted,
            _ => {}
        }
        text
    })
}

/// `value` in a number section; `None` for a negative one that rounds to zero.
fn render(
    section: &Section<'_>,
    value: f64,
    shown: Shown<'_>,
) -> Result<Option<String>, FormulaError> {
    if section.tokens.contains(&Token::General) {
        let mut text = String::new();
        for token in &section.tokens {
            match token {
                Token::General => {
                    text.push_str(&shown_general(value, shown));
                }
                other @ (Token::Literal(_)
                | Token::Digit(_)
                | Token::Point
                | Token::Percent
                | Token::Exponent { .. }) => text.push_str(literal_text(other)),
            }
        }
        return Ok(Some(text));
    }

    // A `%` after the exponent is literal text (`0.0E+00%` writes `1.0E+00%` for 1).
    let exponent_at = section
        .tokens
        .iter()
        .position(|token| matches!(token, Token::Exponent { .. }))
        .unwrap_or(section.tokens.len());
    let percents = section.tokens[..exponent_at]
        .iter()
        .filter(|token| **token == Token::Percent)
        .count();
    let scaled =
        value * PERCENT_SCALE.powi(percents as i32) / THOUSANDS_SCALE.powi(section.thousands_scale);
    if !scaled.is_finite() {
        return Err(FormulaError::Value);
    }

    let layout = Layout::of(&section.tokens);
    let (mantissa, exponent) = match layout.exponent_digits {
        Some(_) => scientific_parts(scaled, &layout),
        None => (scaled, 0),
    };
    let rounded = Decimal::of(mantissa).round(layout.fraction_digits as i32, Rounding::Nearest);
    let mut integer = rounded.integer_digits();
    // A scientific zero fills every integer placeholder with 0 (`##0.0E+0` writes `000.0E+0`).
    let zeros = if layout.exponent_digits.is_some() && rounded.is_zero() {
        layout.integer_placeholders
    } else {
        layout.integer_zeros
    };
    if integer.len() < zeros {
        integer.insert_str(0, &"0".repeat(zeros - integer.len()));
    }
    if section.grouped {
        integer = grouped(&integer);
    }

    // A section of text alone keeps the minus sign of a number that rounds to
    // zero; a point is enough to lose it.
    let shows_number = layout.has_point || layout.integer_placeholders + layout.fraction_digits > 0;
    if value < 0.0 && shows_number && rounded.is_zero() {
        return Ok(None);
    }

    let mut text = String::new();
    if value < 0.0 {
        text.push('-');
    }
    write_tokens(
        section,
        &layout,
        &Digits {
            integer: &integer,
            fraction: &rounded.fraction_digits(),
            exponent,
            decimal: shown.decimal(),
            group: shown.group(),
        },
        &mut text,
    );
    Ok(Some(text))
}

const fn literal_text<'a>(token: &Token<'a>) -> &'a str {
    match token {
        Token::Literal(text) => text,
        Token::Percent => "%",
        Token::Point => ".",
        Token::Digit(_) | Token::Exponent { .. } | Token::General => "",
    }
}

/// Where the digit placeholders of a section sit.
struct Layout {
    integer_placeholders: usize,
    /// Integer digits always written: the placeholders from the first `0`
    /// on, so `0#` writes `05` and `#0` writes `5`.
    integer_zeros: usize,
    has_point: bool,
    fraction_digits: usize,
    exponent_digits: Option<usize>,
}

impl Layout {
    fn of(tokens: &[Token<'_>]) -> Self {
        let mut layout = Self {
            integer_placeholders: 0,
            integer_zeros: 0,
            has_point: false,
            fraction_digits: 0,
            exponent_digits: None,
        };

        for token in tokens {
            match token {
                Token::Point => layout.has_point = true,
                Token::Exponent { .. } => layout.exponent_digits = Some(0),
                Token::Digit(placeholder) => match layout.exponent_digits.as_mut() {
                    Some(count) => *count += 1,
                    None if layout.has_point => layout.fraction_digits += 1,
                    None => {
                        layout.integer_placeholders += 1;
                        layout.integer_zeros +=
                            usize::from(*placeholder == '0' || layout.integer_zeros > 0);
                    }
                },
                Token::Literal(_) | Token::Percent | Token::General => {}
            }
        }
        layout
    }
}

/// The mantissa and exponent of a scientific format: the exponent is a
/// multiple of the section's integer placeholders (three in `##0.0E+0`), and
/// the rounded mantissa has fewer integer digits than that multiple.
fn scientific_parts(value: f64, layout: &Layout) -> (f64, i32) {
    if value == 0.0 {
        return (0.0, 0);
    }

    let step = i32::try_from(layout.integer_placeholders.max(1)).unwrap_or(i32::MAX);
    let decimal = Decimal::of(value);
    let mut exponent = (decimal.point - 1).div_euclid(step) * step;
    let mantissa_at = |exponent: i32| {
        Decimal {
            point: decimal.point - exponent,
            ..decimal.clone()
        }
        .round(
            i32::try_from(layout.fraction_digits).unwrap_or(i32::MAX),
            Rounding::Nearest,
        )
    };
    let mut rounded = mantissa_at(exponent);
    // Rounding can carry into one more integer digit, as 9.99 to 10.0.
    if rounded.point > step {
        exponent += step;
        rounded = mantissa_at(exponent);
    }
    (rounded.to_f64(), exponent)
}

/// `integer` with a `,` between each three digits from the right; writers
/// put the locale's group separator in its place.
fn grouped(integer: &str) -> String {
    let mut text = String::with_capacity(integer.len() + integer.len().div_euclid(GROUP_SIZE));
    for (index, digit) in integer.char_indices() {
        if index != 0 && (integer.len() - index).is_multiple_of(GROUP_SIZE) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// The ASCII digit strings a section's placeholders consume.
struct Digits<'a> {
    integer: &'a str,
    fraction: &'a str,
    exponent: i32,
    decimal: &'a str,
    group: &'a str,
}

/// `.0` has no place for whole digits and writes them all the same.
const fn unplaced_integer<'a>(integer: &'a [u8], layout: &Layout) -> &'a [u8] {
    if layout.integer_placeholders == 0 {
        integer
    } else {
        &[]
    }
}

fn push_integer(integer: &[u8], group: &str, text: &mut String) {
    for &byte in integer {
        push_integer_byte(byte, group, text);
    }
}

/// An integer digit, or the locale's group separator for [`grouped`]'s `,`.
fn push_integer_byte(byte: u8, group: &str, text: &mut String) {
    if byte == b',' {
        text.push_str(group);
    } else {
        text.push(char::from(byte));
    }
}

/// Writes the section with its placeholders filled. Integer digits fill the
/// integer placeholders from the right, and digits beyond them go before the
/// first placeholder; fraction digits fill from the left.
fn write_tokens(section: &Section<'_>, layout: &Layout, digits: &Digits<'_>, text: &mut String) {
    let integer = digits.integer.as_bytes();
    let fraction = digits.fraction.as_bytes();
    let overflow = integer.len().saturating_sub(layout.integer_placeholders);
    let missing = layout.integer_placeholders - (integer.len() - overflow);
    let mut integer_slot = 0usize;
    let mut fraction_slot = 0usize;
    let mut exponent_written = false;
    let mut unplaced = unplaced_integer(integer, layout);
    let mut after_point = false;
    let mut in_exponent = false;

    for token in &section.tokens {
        match token {
            Token::Digit(_) if in_exponent => {
                if !exponent_written {
                    let width = layout.exponent_digits.unwrap_or(1);
                    push_exponent_digits(digits.exponent, width, text);
                    exponent_written = true;
                }
            }
            Token::Digit(placeholder) if after_point => {
                match fraction.get(fraction_slot) {
                    Some(&digit) => text.push(char::from(digit)),
                    None if *placeholder == '0' => text.push('0'),
                    None if *placeholder == '?' => text.push(' '),
                    None => {}
                }
                fraction_slot += 1;
            }
            Token::Digit(placeholder) => {
                if integer_slot == 0 {
                    push_integer(&integer[..overflow], digits.group, text);
                }
                if integer_slot >= missing {
                    push_integer_byte(
                        integer[overflow + integer_slot - missing],
                        digits.group,
                        text,
                    );
                } else if *placeholder == '?' {
                    text.push(' ');
                } else {
                    // A `#` before the number's digits writes nothing; the
                    // digits are already padded with a zero per `0`.
                }
                integer_slot += 1;
            }
            Token::Point => {
                push_integer(std::mem::take(&mut unplaced), digits.group, text);
                after_point = true;
                text.push_str(digits.decimal);
            }
            Token::Exponent { always_signed } => {
                in_exponent = true;
                text.push('E');
                if digits.exponent < 0 {
                    text.push('-');
                } else if *always_signed {
                    text.push('+');
                } else {
                    // `E-` leaves a positive exponent unsigned.
                }
            }
            other @ (Token::Literal(_) | Token::Percent | Token::General) => {
                text.push_str(literal_text(other))
            }
        }
    }
}

/// The denominator of a fraction format: digit placeholders (`?/??` allows
/// up to 99) or a fixed number (`?/16`).
#[derive(Debug, PartialEq)]
enum Denominator {
    Digits(Vec<char>),
    Fixed(u32),
}

/// A fraction section, such as `# ?/?`, `?/?`, `# ??/100` or `#,##0 ??/??`:
/// literal text, an optional whole-number part, the numerator's and the
/// denominator's placeholders, and literal text after them.
#[derive(Debug)]
struct Fraction {
    prefix: String,
    /// The whole-number part's placeholders, without its grouping commas.
    integer: Option<Vec<char>>,
    grouped: bool,
    separator: String,
    numerator: Vec<char>,
    denominator: Denominator,
    suffix: String,
}

/// The literal text of a stretch of a format code: quoted text, escapes,
/// padding and colours resolved. `None` when it holds a placeholder or a date
/// letter.
fn literal_part(code: &str) -> Option<String> {
    let section = parse_section(code)?;
    let mut text = String::new();
    for token in &section.tokens {
        match token {
            Token::Literal(literal) => text.push_str(literal),
            Token::Point => text.push('.'),
            Token::Percent | Token::Digit(_) | Token::Exponent { .. } | Token::General => {
                return None;
            }
        }
    }
    Some(text)
}

/// The byte index of the fraction's `/` in `code`, outside quotes, escapes
/// and brackets.
fn fraction_slash(code: &str) -> Option<usize> {
    let mut quoted = false;
    let mut escaped = false;
    let mut bracketed = false;
    for (index, ch) in code.char_indices() {
        match ch {
            _ if escaped => escaped = false,
            '\\' if !quoted => escaped = true,
            '"' if !bracketed => quoted = !quoted,
            '[' if !quoted => bracketed = true,
            ']' if bracketed => bracketed = false,
            '/' if !quoted && !bracketed => return Some(index),
            _ => {}
        }
    }
    None
}

const fn is_placeholder(ch: char) -> bool {
    matches!(ch, '0' | '#' | '?')
}

impl Fraction {
    /// The fraction layout of a section, or `None` when it is not one: a `/`
    /// with digit placeholders right before it and placeholders or digits
    /// right after it.
    fn parse(code: &str) -> Option<Self> {
        // A fast byte search first: most codes have no `/`.
        if !code.contains('/') {
            return None;
        }
        let slash = fraction_slash(code)?;
        let (head, tail) = (&code[..slash], &code[slash + 1..]);

        let denominator_len = tail
            .find(|ch: char| !(ch.is_ascii_digit() || ch == '#' || ch == '?'))
            .unwrap_or(tail.len());
        let denominator_text = &tail[..denominator_len];
        let denominator = if denominator_text.is_empty() {
            return None;
        } else if denominator_text.bytes().all(|byte| byte.is_ascii_digit())
            && !denominator_text.starts_with('0')
        {
            Denominator::Fixed(denominator_text.parse().ok()?)
        } else {
            Denominator::Digits(denominator_text.chars().collect())
        };

        let numerator_start = head
            .char_indices()
            .rev()
            .take_while(|&(_, ch)| is_placeholder(ch))
            .last()
            .map(|(index, _)| index)?;
        let numerator = head[numerator_start..].chars().collect();
        let before = &head[..numerator_start];

        // The whole-number part: the last run of placeholders and grouping
        // commas before the numerator, apart from it by literal text.
        let integer_end = before
            .char_indices()
            .rev()
            .find(|&(_, ch)| is_placeholder(ch))
            .map(|(index, ch)| index + ch.len_utf8());
        let (prefix, integer, grouped, separator) = match integer_end {
            Some(end) => {
                let start = before[..end]
                    .char_indices()
                    .rev()
                    .take_while(|&(_, ch)| is_placeholder(ch) || ch == ',')
                    .last()
                    .map_or(end, |(index, _)| index);
                let run = &before[start..end];
                (
                    &before[..start],
                    Some(run.chars().filter(|&ch| ch != ',').collect()),
                    run.contains(','),
                    literal_part(&before[end..])?,
                )
            }
            None => (before, None, false, String::new()),
        };

        Some(Self {
            prefix: literal_part(prefix)?,
            integer,
            grouped,
            separator,
            numerator,
            denominator,
            suffix: literal_part(&tail[denominator_len..])?,
        })
    }

    /// The value written as Excel shows it: an optional whole number, then the
    /// closest fraction the denominator allows. A fraction that rounds to
    /// zero leaves spaces in its place, as wide as the numerator, the slash
    /// and the denominator, unless a `0` holds the numerator's place, and one
    /// that rounds to a whole carries into the whole number. A negative keeps
    /// its sign when a whole number is shown,
    /// even one that rounds to `-0`; without one, a fraction that rounds to
    /// zero has no sign. `None` past Excel's largest numerator.
    fn render(&self, value: f64, group: &str) -> Option<String> {
        const NUMERATOR_LIMIT: f64 = i32::MAX as f64;
        // Excel works with every bit: 0.3 is 2/7, but 1.3 is 1 1/3.
        let magnitude = value.abs();
        let (mut whole, part) = if self.integer.is_some() {
            let whole = magnitude.trunc();
            (whole, magnitude - whole)
        } else {
            (0.0, magnitude)
        };
        let (mut numerator, denominator) = match &self.denominator {
            Denominator::Fixed(denominator) => (
                round_decimal(part * f64::from(*denominator), 0, Rounding::Nearest),
                f64::from(*denominator),
            ),
            Denominator::Digits(digits) => {
                excel_fraction(part, 10_u32.pow(u32_from_usize(digits.len())) - 1)
            }
        };
        if self.integer.is_some() && numerator >= denominator {
            whole += 1.0;
            numerator = 0.0;
        }
        if numerator >= NUMERATOR_LIMIT {
            return None;
        }

        let mut text = String::new();
        if value < 0.0 && (self.integer.is_some() || numerator > 0.0) {
            text.push('-');
        }
        text.push_str(&self.prefix);
        if let Some(placeholders) = &self.integer {
            // Zero has no integer digits.
            let digits = Decimal::of(whole).integer_digits();
            let mut integer = filled_left(&digits, placeholders);
            if integer.trim().is_empty() && numerator == 0.0 {
                integer = "0".into();
            }
            text.push_str(&if self.grouped {
                grouped(&integer).replace(',', group)
            } else {
                integer
            });
            text.push_str(&self.separator);
            if numerator == 0.0 && !self.numerator.contains(&'0') {
                let denominator_width = match &self.denominator {
                    Denominator::Digits(digits) => digits.len(),
                    Denominator::Fixed(denominator) => usize_from_u32(denominator.ilog10()) + 1,
                };
                push_spaces(&mut text, self.numerator.len() + 1 + denominator_width);
                text.push_str(&self.suffix);
                return Some(text);
            }
        }
        // Zero has no integer digits; an improper fraction of zero is `0/1`.
        let numerator_digits = Decimal::of(numerator).integer_digits();
        text.push_str(&filled_left(
            if numerator_digits.is_empty() {
                "0"
            } else {
                &numerator_digits
            },
            &self.numerator,
        ));
        text.push('/');
        match &self.denominator {
            Denominator::Fixed(denominator) => text.push_str(&denominator.to_string()),
            Denominator::Digits(placeholders) => {
                text.push_str(&filled_right(
                    &Decimal::of(denominator).integer_digits(),
                    placeholders,
                ));
            }
        }
        text.push_str(&self.suffix);
        Some(text)
    }
}

fn push_spaces(text: &mut String, count: usize) {
    text.extend(std::iter::repeat_n(' ', count));
}

/// `digits` right-aligned in the placeholders: `0` pads with a zero, `?`
/// with a space, `#` with nothing. Digits beyond the placeholders stay.
fn filled_left(digits: &str, placeholders: &[char]) -> String {
    let missing = placeholders.len().saturating_sub(digits.len());
    let mut text: String = placeholders[..missing]
        .iter()
        .filter_map(|&placeholder| pad(placeholder))
        .collect();
    text.push_str(digits);
    text
}

/// `digits` left-aligned in the placeholders, padded on the right.
fn filled_right(digits: &str, placeholders: &[char]) -> String {
    let mut text = digits.to_owned();
    if let Some(rest) = placeholders.get(digits.len()..) {
        text.extend(rest.iter().filter_map(|&placeholder| pad(placeholder)));
    }
    text
}

const fn pad(placeholder: char) -> Option<char> {
    match placeholder {
        '0' => Some('0'),
        '?' => Some(' '),
        _ => None,
    }
}

/// The fraction Excel writes for `value` with a denominator of at most
/// `max_denominator`, as numerator and denominator: the last convergent of
/// `value`'s continued fraction within the bound, computed in doubles as
/// Excel computes it. Excel takes no semiconvergent, so `0.14159265` with
/// `??/??` is 1/7, not the closer 14/99 (read off in Excel 16.0 on 3,024
/// fractions).
fn excel_fraction(value: f64, max_denominator: u32) -> (f64, f64) {
    let max = f64::from(max_denominator);
    // The two latest convergents, oldest first, starting from 0/1 and 1/0.
    let (mut p0, mut q0, mut p1, mut q1) = (0.0, 1.0, 1.0, 0.0);
    let mut rest = value;
    loop {
        let term = rest.floor();
        let next_q = term * q1 + q0;
        if next_q > max {
            return (p1, q1);
        }
        (p0, q0, p1, q1) = (p1, q1, term * p1 + p0, next_q);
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
