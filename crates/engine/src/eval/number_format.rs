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

/// The smallest and the largest double that have the 15 significant digits of
/// `magnitude` (finite, not negative).
pub(super) fn significant_bounds(magnitude: f64) -> (f64, f64) {
    if magnitude == 0.0 {
        return (0.0, 0.0);
    }
    let rounded = rounded_digits(magnitude, SIGNIFICANT_DIGITS);
    let center = significant(magnitude);
    // Half a unit of the last digit lies on each side. Just below a power of
    // ten the last digit is worth a tenth.
    let half_above = 0.5 * 10.0f64.powi(rounded.exponent - 14);
    let half_below = if rounded.digits == 1 {
        half_above * 0.1
    } else {
        half_above
    };
    // The nearest double to a bound may lie one step past it.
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
/// [`super::date::format_date_serial`] reads.
const fn is_date_letter(ch: char) -> bool {
    matches!(ch.to_ascii_lowercase(), 'd' | 'm' | 'y' | 'h' | 's')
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

/// [`format_number`] with the separators and names of `shown`.
fn format_number_shown(
    number: f64,
    code: &str,
    shown: Shown<'_>,
) -> Result<Option<String>, FormulaError> {
    let Some((part, value)) = section_for(number, code) else {
        return Ok(Some(shown_general(number, shown)));
    };
    if let Some(fraction) = Fraction::parse(part) {
        return Ok(Some(fraction.render(value, shown.group())));
    }
    let Some(section) = parse_section(part) else {
        return super::date::format_date_serial(value, part, shown);
    };
    render(&section, value, shown).map(Some)
}

/// The colors a section can name; `Color1` to `Color56` are the others.
const COLORS: [&str; 8] = [
    "black", "blue", "cyan", "green", "magenta", "red", "white", "yellow",
];
const COLOR_COUNT: u8 = 56;

/// Whether a section can have `[inside]`: a color, a condition, a currency or
/// locale tag, a digit shape or an elapsed time.
fn is_known_bracket(inside: &str) -> bool {
    let lower = inside.to_ascii_lowercase();
    inside.starts_with(['$', '<', '>', '=', '~'])
        || lower.starts_with("dbnum")
        || lower.starts_with("natnum")
        || COLORS.contains(&lower.as_str())
        || lower.strip_prefix("color").is_some_and(|index| {
            index
                .trim()
                .parse()
                .is_ok_and(|color: u8| (1..=COLOR_COUNT).contains(&color))
        })
        || super::date::is_elapsed_unit(inside)
}

/// What a section of a code has, as far as it decides whether TEXT takes it.
#[derive(Default)]
struct SectionParts {
    digits: bool,
    general: bool,
    text: bool,
    /// A date or time code, or a letter Excel reserves for one.
    date: bool,
    elapsed: bool,
    meridiem: bool,
    colon: bool,
}

impl SectionParts {
    /// Whether the parts cannot stand in one section, the `number`th from 1.
    const fn conflict(&self, number: usize) -> bool {
        (self.digits && (self.text || self.date || self.colon || number == MAX_SECTIONS))
            || (self.general && self.text)
            || (self.elapsed && self.meridiem)
    }
}

/// Whether TEXT refuses `code` with `#VALUE!`, as Excel 16.0 does: letters
/// beside digits that need quotes (`0 kg`), a fifth section, a section after
/// the text section, digits in the text section, `_` or `*` without its
/// character, an exponent without digits, or an unknown bracket.
pub(super) fn is_malformed(code: &str) -> bool {
    let mut number = 1;
    let mut parts = SectionParts::default();
    let mut rest = code;
    let mut previous = None;
    while let Some(ch) = rest.chars().next() {
        let at = rest;
        rest = &rest[ch.len_utf8()..];
        let mut skip_char = || match rest.chars().next() {
            Some(skipped) => {
                rest = &rest[skipped.len_utf8()..];
                true
            }
            None => false,
        };
        let starts_with = |word: &str| {
            at.get(..word.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(word))
        };
        match ch {
            '"' => rest = rest.split_once('"').map_or("", |(_, after)| after),
            '\\' => {
                skip_char();
            }
            '_' | '*' => {
                if !skip_char() {
                    return true;
                }
            }
            '[' => {
                let Some((inside, after)) = rest.split_once(']') else {
                    return true;
                };
                let elapsed = super::date::is_elapsed_unit(inside);
                if !is_known_bracket(inside) || (elapsed && parts.elapsed) {
                    return true;
                }
                parts.elapsed |= elapsed;
                parts.date |= elapsed;
                rest = after;
                previous = Some(']');
                continue;
            }
            ';' => {
                number += 1;
                if parts.conflict(number - 1) || parts.text || number > MAX_SECTIONS {
                    return true;
                }
                parts = SectionParts::default();
            }
            '@' => parts.text = true,
            // The fraction of a second is part of its code: `ss.00`.
            '.' if matches!(previous, Some('s' | 'S' | ']')) && parts.date => {
                rest = rest.trim_start_matches('0');
            }
            '0' | '#' | '?' => parts.digits = true,
            ':' => parts.colon = true,
            '/' if matches!(previous, None | Some(';')) && rest.starts_with('0') => return true,
            _ if starts_with("general") => {
                parts.general = true;
                rest = &at["general".len()..];
            }
            _ if starts_with("am/pm") || starts_with("a/p") => {
                parts.meridiem = true;
                parts.date = true;
                rest = &at[if starts_with("a/p") { 3 } else { 5 }..];
            }
            'E' | 'e' if rest.starts_with(['+', '-']) => {
                if !rest[1..].starts_with(['0', '#', '?']) {
                    return true;
                }
            }
            'N' | 'n' | 'E' | 'B' => return true,
            'b' | 'e' => parts.date = true,
            _ if is_date_letter(ch) || matches!(ch, 'g' | 'G') => parts.date = true,
            _ if !ch.is_ascii() && (ch.is_lowercase() || ch.is_uppercase()) => parts.date = true,
            _ => {}
        }
        previous = Some(ch);
    }
    parts.conflict(number)
}

/// `text` as the text section of `code` shows it: the fourth section, or the
/// last one when it holds `@`. A code without one shows the text unchanged.
pub(super) fn format_text(text: &str, code: &str) -> String {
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
            '"' => shown.extend(chars.by_ref().take_while(|&next| next != '"')),
            '\\' => shown.extend(chars.next()),
            '_' => {
                chars.next();
                shown.push(' ');
            }
            '*' => {
                chars.next();
            }
            '[' => {
                chars.by_ref().find(|&next| next == ']');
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
    let general = || shown_general(number, shown);
    let Some((part, value)) = section_for(number, code) else {
        return general();
    };
    if let Some(fraction) = Fraction::parse(part) {
        return fraction.render(value, shown.group());
    }
    let Some(section) = parse_section(part) else {
        return match super::date::format_date_serial(value, part, shown) {
            Ok(text) => text.unwrap_or_else(general),
            Err(_) => "#".into(),
        };
    };
    render(&section, value, shown).unwrap_or_default()
}

/// `number` as General shows it in a standard-width cell, which is also what
/// TEXT gives: `TEXT(1/3,"General")` is 0.333333333.
fn shown_general(number: f64, shown: Shown<'_>) -> String {
    let text = cell_general_text(number, GENERAL_WIDTH).unwrap_or_default();
    text.replacen('.', shown.decimal(), 1)
}

/// A number as Excel's General format shows it in a cell `width` characters
/// wide, the minus sign not counted, as the grid's `formatGeneral` writes it:
/// rounded to the digits that fit, in scientific notation when the whole
/// part does not fit or the number is below 0.0001; `None` when no form fits.
fn cell_general_text(number: f64, width: usize) -> Option<String> {
    let decimal = Decimal::of(number);
    if decimal.is_zero() {
        return Some("0".into());
    }
    let exponent = decimal.point - 1;
    let columns = i32::try_from(width).unwrap_or(i32::MAX);
    let plain = (-4..columns).contains(&exponent).then(|| {
        let places = (columns - exponent.max(0) - 2).max(0);
        let mut text = String::new();
        push_plain(&decimal.clone().round(places, Rounding::Nearest), &mut text);
        text
    });
    let text = plain
        .filter(|text| text.len() <= width && text != "0")
        .or_else(|| general_scientific(&decimal, width))?;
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

/// The section of `code` that shows `number`, and the value it shows;
/// `None` for the Text format, `@` alone, which shows a number as General
/// would.
fn section_for(number: f64, code: &str) -> Option<(&str, f64)> {
    let (all_parts, mut count) = sections(code);
    // A last section that holds `@` is the text section, which numbers skip.
    // `contains` is a fast byte search; most codes have no `@`.
    if count < MAX_SECTIONS && code.contains('@') && has_text_placeholder(all_parts[count - 1]) {
        if count == 1 {
            return None;
        }
        count -= 1;
    }
    let parts = &all_parts[..count];
    // `contains` is a fast byte search; most codes have no brackets.
    let conditional = if code.contains('[') {
        conditional_section(parts, number)
    } else {
        None
    };
    Some(conditional.unwrap_or_else(|| match (parts.len(), number) {
        (1, _) => (parts[0], number),
        (_, value) if value < 0.0 => (parts[1], number.abs()),
        (2.., value) if value == 0.0 && parts.len() >= 3 => (parts[2], number),
        _ => (parts[0], number),
    }))
}

/// The section that a code with a condition, such as `[>=100]`, chooses
/// for `number`, and the value it shows; `None` when no section has a
/// condition. Of the first two sections, the first whose condition `number`
/// meets wins. Otherwise the third wins when both have conditions, the
/// second when only the first has one, and the first when it has none or no
/// other section exists. A section that only negative numbers meet shows the
/// magnitude, as the negative section does; the others keep the sign. The
/// first section does this only when more sections follow. The grid's
/// formatter chooses the same way.
fn conditional_section<'a>(parts: &[&'a str], number: f64) -> Option<(&'a str, f64)> {
    if !parts.iter().any(|part| section_condition(part).is_some()) {
        return None;
    }
    let first_part = *parts.first()?;
    let first = section_condition(first_part);
    let second_part = parts.get(1).copied();
    let second = second_part.and_then(section_condition);
    if let Some(condition) = first.filter(|condition| condition.meets(number)) {
        let negative = parts.len() > 1 && condition.only_negative();
        return Some((first_part, if negative { -number } else { number }));
    }
    if let (Some(part), Some(condition)) = (second_part, second) {
        if condition.meets(number) {
            return Some((
                part,
                if condition.only_negative() {
                    -number
                } else {
                    number
                },
            ));
        }
    }
    let part = match (first, second) {
        (Some(_), Some(_)) => parts.get(2).copied().unwrap_or(first_part),
        (Some(_), None) => second_part.unwrap_or(first_part),
        (None, _) => first_part,
    };
    Some((part, number))
}

/// A comparison in a section's brackets, such as `[<=100]`.
#[derive(Clone, Copy)]
struct Condition {
    operator: Comparison,
    operand: f64,
}

#[derive(Clone, Copy)]
enum Comparison {
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    Equal,
    NotEqual,
}

impl Condition {
    /// Reads the text inside the brackets: an operator, optional spaces and
    /// a decimal number, such as `>=100` or `<-2.5`.
    fn parse(content: &str) -> Option<Self> {
        const OPERATORS: [(&str, Comparison); 6] = [
            ("<=", Comparison::LessOrEqual),
            (">=", Comparison::GreaterOrEqual),
            ("<>", Comparison::NotEqual),
            ("<", Comparison::Less),
            (">", Comparison::Greater),
            ("=", Comparison::Equal),
        ];
        let (operator, rest) = OPERATORS.iter().find_map(|&(text, operator)| {
            content.strip_prefix(text).map(|rest| (operator, rest))
        })?;
        let number = rest.trim_start();
        let is_decimal = !number.starts_with('+')
            && number.bytes().all(|byte| {
                byte.is_ascii_digit() || matches!(byte, b'.' | b'-' | b'+' | b'e' | b'E')
            });
        let operand = number.parse().ok().filter(|_| is_decimal)?;
        Some(Self { operator, operand })
    }

    fn meets(self, value: f64) -> bool {
        match self.operator {
            Comparison::Less => value < self.operand,
            Comparison::LessOrEqual => value <= self.operand,
            Comparison::Greater => value > self.operand,
            Comparison::GreaterOrEqual => value >= self.operand,
            Comparison::Equal => value == self.operand,
            Comparison::NotEqual => value != self.operand,
        }
    }

    fn only_negative(self) -> bool {
        match self.operator {
            Comparison::Less => self.operand <= 0.0,
            Comparison::LessOrEqual | Comparison::Equal => self.operand < 0.0,
            Comparison::Greater | Comparison::GreaterOrEqual | Comparison::NotEqual => false,
        }
    }
}

/// The first condition among the brackets of `section`; colors and other
/// brackets are skipped.
fn section_condition(section: &str) -> Option<Condition> {
    let mut rest = section;
    loop {
        let inside = &rest[bracket_start(rest)? + 1..];
        let close = inside.find(']')?;
        if let Some(condition) = Condition::parse(&inside[..close]) {
            return Some(condition);
        }
        rest = &inside[close + 1..];
    }
}

/// Where the first `[` outside quotes and escapes is.
fn bracket_start(section: &str) -> Option<usize> {
    let mut quoted = false;
    let mut escaped = false;
    section.char_indices().find_map(|(index, ch)| {
        let open = !quoted && !escaped && ch == '[';
        match ch {
            _ if escaped => escaped = false,
            '\\' if !quoted => escaped = true,
            '"' => quoted = !quoted,
            _ => {}
        }
        open.then_some(index)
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

fn render(section: &Section<'_>, value: f64, shown: Shown<'_>) -> Result<String, FormulaError> {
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
        return Ok(text);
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

    let mut text = String::new();
    if rounded.negative && !rounded.is_zero() {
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
    Ok(text)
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
    fraction_digits: usize,
    exponent_digits: Option<usize>,
}

impl Layout {
    fn of(tokens: &[Token<'_>]) -> Self {
        let mut layout = Self {
            integer_placeholders: 0,
            integer_zeros: 0,
            fraction_digits: 0,
            exponent_digits: None,
        };
        let mut after_point = false;
        for token in tokens {
            match token {
                Token::Point => after_point = true,
                Token::Exponent { .. } => layout.exponent_digits = Some(0),
                Token::Digit(placeholder) => match layout.exponent_digits.as_mut() {
                    Some(count) => *count += 1,
                    None if after_point => layout.fraction_digits += 1,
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
                    integer[..overflow]
                        .iter()
                        .for_each(|&byte| push_integer_byte(byte, digits.group, text));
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
                after_point = true;
                if !fraction.is_empty() || layout.fraction_digits > 0 {
                    text.push_str(digits.decimal);
                }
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
    /// and the denominator, and one that rounds to a whole carries into the
    /// whole number. A negative keeps its sign when a whole number is shown,
    /// even one that rounds to `-0`; without one, a fraction that rounds to
    /// zero has no sign.
    fn render(&self, value: f64, group: &str) -> String {
        let magnitude = significant(value.abs());
        let (mut whole, part) = if self.integer.is_some() {
            let whole = magnitude.trunc();
            (whole, significant(magnitude - whole))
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
            if numerator == 0.0 {
                let denominator_width = match &self.denominator {
                    Denominator::Digits(digits) => digits.len(),
                    Denominator::Fixed(denominator) => usize_from_u32(denominator.ilog10()) + 1,
                };
                push_spaces(&mut text, self.numerator.len() + 1 + denominator_width);
                text.push_str(&self.suffix);
                return text;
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
        text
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
