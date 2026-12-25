//! Writes a number through the tokens of its section.

use std::ops::Range;

use super::tokens::{Section, Token};
use super::{
    excel_fraction, round_decimal, shown_general, Decimal, Rounding, NUMERATOR_LIMIT,
    PERCENT_SCALE, THOUSANDS_SCALE,
};
use crate::convert::u32_from_usize;
use crate::eval::number_locale::Shown;
use crate::types::FormulaError;

const GROUP_SIZE: usize = 3;
/// Excel reads the fewest places that can group, `0,0`, as `0,000` before an exponent.
const GROUPED_PLACES: usize = 4;

/// What a place without a digit shows.
const fn padding(placeholder: char) -> Option<char> {
    match placeholder {
        '0' => Some('0'),
        '?' => Some(' '),
        _ => None,
    }
}

/// Digits that fill their places from the right, across the text between them. Digits beyond the
/// places go before the first one.
struct Places<'a> {
    digits: &'a [u8],
    /// The places not written yet.
    left: usize,
    group: Option<&'a str>,
    started: bool,
}

impl<'a> Places<'a> {
    const fn new(digits: &'a str, places: usize, group: Option<&'a str>) -> Self {
        Self {
            digits: digits.as_bytes(),
            left: places,
            group,
            started: false,
        }
    }

    fn push(&self, digit: char, place: usize, text: &mut String) {
        text.push(digit);
        if place > 0 && place.is_multiple_of(GROUP_SIZE) {
            text.push_str(self.group.unwrap_or_default());
        }
    }

    /// The digit at `place`, counted from the right.
    fn digit(&self, place: usize) -> Option<char> {
        let index = self.digits.len().checked_sub(place + 1)?;
        Some(char::from(self.digits[index]))
    }

    /// The digits beyond the places, once.
    fn write_beyond(&mut self, text: &mut String) {
        if std::mem::replace(&mut self.started, true) {
            return;
        }
        for place in (self.left..self.digits.len()).rev() {
            if let Some(digit) = self.digit(place) {
                self.push(digit, place, text);
            }
        }
    }

    fn write(&mut self, placeholder: char, text: &mut String) {
        self.write_beyond(text);
        let Some(place) = self.left.checked_sub(1) else {
            return;
        };
        self.left = place;
        match self.digit(place).or_else(|| padding(placeholder)) {
            Some(' ') => text.push(' '),
            Some(digit) => self.push(digit, place, text),
            None => {}
        }
    }
}

/// Returns `None` for a negative value that rounds to zero.
pub(super) fn render(
    section: &Section<'_>,
    value: f64,
    shown: Shown<'_>,
) -> Result<Option<String>, FormulaError> {
    if section.tokens.contains(&Token::General) {
        let mut text = String::new();
        for token in &section.tokens {
            if *token == Token::General {
                text.push_str(&shown_general(value, shown));
            } else {
                text.push_str(token.literal());
            }
        }
        return Ok(Some(text));
    }

    let layout = Layout::of(section);
    let scaled =
        value * PERCENT_SCALE.powi(layout.percents) / THOUSANDS_SCALE.powi(section.thousands_scale);
    if !scaled.is_finite() || section.refused {
        return Err(FormulaError::Value);
    }

    let written_fraction = layout.has_slash.then(|| Fraction::of(&section.tokens));
    if let Some(fraction) = written_fraction.flatten() {
        let group = section.grouped.then(|| shown.group());
        return fraction
            .render(scaled, group)
            .map(Some)
            .ok_or(FormulaError::Value);
    }

    let (mantissa, exponent) = match layout.exponent_places {
        Some(_) => scientific_parts(scaled, &layout),
        None => (scaled, 0),
    };
    let rounded = Decimal::of(mantissa).round(layout.decimals as i32, Rounding::Nearest);
    // A section of text alone keeps the minus sign of a number that rounds to
    // zero; a point is enough to lose it.
    let shows_number = layout.has_point || layout.whole_places + layout.decimals > 0;
    if value < 0.0 && shows_number && rounded.is_zero() && layout.exponent_places.is_none() {
        return Ok(None);
    }

    // A scientific zero fills every whole place with 0 (`##0.0E+0` writes `000.0E+0`).
    let whole = if layout.exponent_places.is_some() && rounded.is_zero() {
        "0".repeat(layout.scientific_places)
    } else {
        rounded.integer_digits()
    };
    let separators = whole.len().div_euclid(GROUP_SIZE);
    let mut text = String::with_capacity(whole.len() + separators + section.tokens.len());
    if value < 0.0 {
        text.push('-');
    }
    let digits = Digits {
        whole: Places::new(
            &whole,
            layout.whole_places,
            section.grouped.then(|| shown.group()),
        ),
        decimals: &rounded.fraction_digits(),
        exponent,
        point: shown.decimal(),
    };
    write_number(&section.tokens, &layout, digits, &mut text);
    Ok(Some(text))
}

#[derive(Default)]
struct Layout {
    whole_places: usize,
    has_point: bool,
    decimals: usize,
    /// Up to a point in the exponent, which has no digits behind it.
    exponent_places: Option<usize>,
    /// The most whole digits before an exponent, which is a multiple of them.
    scientific_places: usize,
    percents: i32,
    has_slash: bool,
}

impl Layout {
    fn of(section: &Section<'_>) -> Self {
        let mut layout = Self::default();
        let mut ends_exponent = false;
        for token in &section.tokens {
            match token {
                Token::Digit(_) => match layout.exponent_places.as_mut() {
                    Some(places) => *places += usize::from(!ends_exponent),
                    None if layout.has_point => layout.decimals += 1,
                    None => layout.whole_places += 1,
                },
                Token::Point if layout.exponent_places.is_some() => ends_exponent = true,
                Token::Point => layout.has_point = true,
                Token::Exponent { .. } => layout.exponent_places = Some(0),
                Token::Percent => layout.percents += 1,
                Token::Slash => layout.has_slash = true,
                Token::Literal(_) | Token::Comma | Token::Denominator(_) | Token::General => {}
            }
        }

        layout.scientific_places = if section.grouped {
            layout.whole_places.max(GROUPED_PLACES)
        } else {
            layout.whole_places
        };
        if layout.exponent_places.is_some() {
            layout.percents = 0;
        }
        layout
    }
}

/// The exponent is a multiple of the whole places (three in `##0.0E+0`), and the rounded mantissa
/// has no more whole digits than that. Without a whole place the mantissa is below 1.
fn scientific_parts(value: f64, layout: &Layout) -> (f64, i32) {
    if value == 0.0 {
        return (0.0, 0);
    }

    let places = i32::try_from(layout.scientific_places).unwrap_or(i32::MAX);
    let step = places.max(1);
    let decimal = Decimal::of(value);
    let mut exponent = (decimal.point - places.min(1)).div_euclid(step) * step;
    let mantissa_at = |exponent: i32| {
        Decimal {
            point: decimal.point - exponent,
            ..decimal.clone()
        }
        .round(
            i32::try_from(layout.decimals).unwrap_or(i32::MAX),
            Rounding::Nearest,
        )
    };
    let mut rounded = mantissa_at(exponent);
    if rounded.is_zero() {
        // Only `.E+0`, which has no place at all: 12.3 is `.E+1`, as 1 is.
        return (0.0, 1);
    }
    // Rounding can carry into one more whole digit, as 9.99 to 10.0.
    if rounded.point > places {
        exponent += step;
        rounded = mantissa_at(exponent);
    }
    (rounded.to_f64(), exponent)
}

struct Digits<'a> {
    whole: Places<'a>,
    decimals: &'a str,
    exponent: i32,
    point: &'a str,
}

#[derive(Clone, Copy)]
enum Part {
    Whole,
    Decimals,
    Exponent,
    /// Behind a point in the exponent.
    ExponentDecimals,
}

fn write_number(tokens: &[Token<'_>], layout: &Layout, digits: Digits<'_>, text: &mut String) {
    let mut whole = digits.whole;
    let mut decimals = digits.decimals.chars();
    let exponent_digits = layout
        .exponent_places
        .map(|_| digits.exponent.unsigned_abs().to_string())
        .unwrap_or_default();
    let exponent_places = layout.exponent_places.unwrap_or_default();
    let mut exponent = Places::new(&exponent_digits, exponent_places, None);
    let mut part = Part::Whole;

    for token in tokens {
        match (token, part) {
            (Token::Digit(placeholder), Part::Whole) => whole.write(*placeholder, text),
            (Token::Digit(placeholder), Part::Exponent) => exponent.write(*placeholder, text),
            (Token::Digit(placeholder), Part::Decimals) => {
                text.extend(decimals.next().or_else(|| padding(*placeholder)));
            }
            (Token::Digit(placeholder), Part::ExponentDecimals) => {
                text.extend(padding(*placeholder));
            }
            (Token::Point, _) => {
                // `.0` has no place for whole digits and writes them all the same.
                whole.write_beyond(text);
                text.push_str(digits.point);
                part = match part {
                    Part::Whole | Part::Decimals => Part::Decimals,
                    Part::Exponent | Part::ExponentDecimals => Part::ExponentDecimals,
                };
            }
            (Token::Exponent { always_signed }, _) => {
                text.push('E');
                if digits.exponent < 0 {
                    text.push('-');
                } else if *always_signed {
                    text.push('+');
                } else {
                    // `E-` leaves a positive exponent unsigned.
                }
                part = Part::Exponent;
            }
            (literal, _) => text.push_str(literal.literal()),
        }
    }
}

/// A fraction such as `# ??/??`, `?/16` or `#,##0" and "?/?`, with text anywhere between.
struct Fraction<'t, 'a> {
    tokens: &'t [Token<'a>],
    numerator: Range<usize>,
    denominator: Range<usize>,
}

impl<'t, 'a> Fraction<'t, 'a> {
    /// The numerator is the last unbroken run of places before the slash and the denominator the
    /// first one behind it, or a written number. Places before the numerator show the whole number.
    fn of(tokens: &'t [Token<'a>]) -> Option<Self> {
        let slash = tokens.iter().position(|token| *token == Token::Slash)?;
        let run = |part: &[Token<'_>]| part.iter().take_while(|token| token.is_place()).count();

        let numerator_end = tokens[..slash].iter().rposition(Token::is_place)? + 1;
        let numerator_places = tokens[..numerator_end]
            .iter()
            .rev()
            .take_while(|token| token.is_place())
            .count();
        let start = tokens[slash..]
            .iter()
            .position(|token| matches!(token, Token::Digit(_) | Token::Denominator(_)))?
            + slash;
        Some(Self {
            tokens,
            numerator: numerator_end - numerator_places..numerator_end,
            denominator: start..start + run(&tokens[start..]).max(1),
        })
    }

    /// The denominator of `?/16`. With places behind it, as in `?/8 0`, Excel finds the fraction
    /// freely and only writes the `8` in place of the denominator's first digits.
    fn fixed_denominator(&self) -> Option<u32> {
        let has_places_behind = self.tokens[self.denominator.end..]
            .iter()
            .any(Token::is_place);
        self.tokens[self.denominator.start]
            .written_denominator()
            .filter(|_| !has_places_behind)
    }

    fn places(&self, range: Range<usize>) -> impl Iterator<Item = char> + '_ {
        self.tokens[range].iter().filter_map(Token::placeholder)
    }

    /// The closest fraction the denominator allows. One that rounds to zero leaves spaces in its
    /// place unless a `0` holds the numerator's place, and one that rounds to a whole carries into
    /// the whole number. A negative keeps its sign when a whole number is shown, even one that
    /// rounds to `-0`; without one, a fraction that rounds to zero has no sign. `None` past Excel's
    /// largest numerator.
    fn render(&self, value: f64, group: Option<&str>) -> Option<String> {
        const WRITTEN_DENOMINATOR_LIMIT: f64 = 32_768.0;
        const MAX_DENOMINATOR_PLACES: usize = 9;

        let whole_places = self.places(0..self.numerator.start).count();
        let has_whole = whole_places > 0;
        // Excel works with every bit: 0.3 is 2/7, but 1.3 is 1 1/3.
        let magnitude = value.abs();
        let (mut whole, part) = if has_whole {
            let whole = magnitude.trunc();
            (whole, magnitude - whole)
        } else {
            (0.0, magnitude)
        };
        let written = self.fixed_denominator();
        let (mut numerator, denominator) = if let Some(fixed) = written.map(f64::from) {
            (round_decimal(part * fixed, 0, Rounding::Nearest), fixed)
        } else {
            let is_written = self.places(self.denominator.clone()).next().is_none();
            let places = if is_written {
                MAX_DENOMINATOR_PLACES
            } else {
                self.denominator.len().min(MAX_DENOMINATOR_PLACES)
            };
            excel_fraction(part, 10_u32.pow(u32_from_usize(places)) - 1)
        };
        if has_whole && numerator >= denominator {
            whole += 1.0;
            numerator = 0.0;
        }
        let limit = if written.is_some() {
            WRITTEN_DENOMINATOR_LIMIT
        } else {
            NUMERATOR_LIMIT
        };
        if numerator >= limit {
            return None;
        }

        let mut text = String::new();
        if value < 0.0 && (has_whole || numerator > 0.0) {
            text.push('-');
        }
        let is_blank = has_whole
            && numerator == 0.0
            && !self
                .places(self.numerator.clone())
                .any(|place| place == '0');
        let mut whole_digits = Decimal::of(whole).integer_digits();
        if whole_digits.is_empty() && is_blank {
            whole_digits.push('0');
        }
        self.write_whole(
            Places::new(&whole_digits, whole_places, group),
            is_blank,
            &mut text,
        );
        if is_blank {
            self.write_blank(&mut text);
        } else {
            self.write_fraction(numerator, denominator, &mut text);
        }
        Some(text)
    }

    /// Everything before the numerator. Text behind a whole number that shows no digit becomes
    /// spaces, or nothing before a numerator that starts with `0` (`# 0/100` writes `50/100`).
    fn write_whole(&self, mut whole: Places<'_>, is_blank: bool, text: &mut String) {
        let head = &self.tokens[..self.numerator.start];
        let whole_end = head
            .iter()
            .rposition(Token::is_place)
            .map_or(head.len(), |last| last + 1);
        let shows_whole =
            !whole.digits.is_empty() || self.places(0..whole_end).any(|place| place == '0');
        for token in &head[..whole_end] {
            if let Token::Digit(placeholder) = token {
                whole.write(*placeholder, text);
            } else {
                text.push_str(token.literal());
            }
        }

        let starts_with_zero = self.places(self.numerator.clone()).next() == Some('0');
        for token in &head[whole_end..] {
            if is_blank || (!shows_whole && !starts_with_zero) {
                push_spaces(text, token.literal().chars().count());
            } else if shows_whole {
                text.push_str(token.literal());
            } else {
                // `# 0/100` with 0.5 is `50/100`.
            }
        }
    }

    /// Spaces for a fraction of zero, up to the last place of the section.
    fn write_blank(&self, text: &mut String) {
        let end = self
            .tokens
            .iter()
            .rposition(Token::is_place)
            .map_or(self.denominator.end, |last| {
                self.denominator.end.max(last + 1)
            });

        // The denominator of 0/1 has one digit.
        let mut missing = self.denominator.len() - 1;
        for (index, token) in self.tokens[..end]
            .iter()
            .enumerate()
            .skip(self.numerator.start)
        {
            let is_missing =
                *token == Token::Digit('#') && missing > 0 && index >= self.denominator.start;
            if is_missing {
                missing -= 1;
            } else if token.is_place() {
                text.push(' ');
            } else if let Some(written) = token.written_denominator() {
                push_spaces(text, written.to_string().len());
            } else {
                push_spaces(text, token.literal().chars().count());
            }
        }

        for token in &self.tokens[end..] {
            text.push_str(token.literal());
        }
    }

    fn write_denominator(&self, written: u32, digits: &str, text: &mut String) {
        if self.fixed_denominator().is_some() {
            text.push_str(digits);
            return;
        }

        let shown = written.to_string();
        let count = shown.len().min(digits.len());
        text.push_str(&shown[..count]);
        push_spaces(text, shown.len() - count);
    }

    fn write_fraction(&self, numerator: f64, denominator: f64, text: &mut String) {
        let mut top = Decimal::of(numerator).integer_digits();
        if top.is_empty() {
            top.push('0');
        }
        let mut top_places = Places::new(&top, self.numerator.len(), None);
        let bottom = Decimal::of(denominator).integer_digits();
        // Each `#` in the denominator and behind it goes for one digit that the denominator lacks.
        // The other places show digits from the left up to the first `0`, and from there on from
        // the right: `1/2 ` for `?/??`, but `1/02` for `0/00`, and `1/8604` for 1/864 in `?/??00`.
        let mut missing = self.denominator.len().saturating_sub(bottom.len());
        let mut from_left = 0;
        let mut silent = missing;
        for place in self
            .places(self.denominator.clone())
            .take_while(|&place| place != '0')
        {
            if place == '#' && silent > 0 {
                silent -= 1;
            } else {
                from_left += 1;
            }
        }
        let (left, rest) = bottom
            .split_at_checked(from_left)
            .unwrap_or((bottom.as_str(), ""));
        let mut left_digits = left.chars();
        let first_zero = self
            .places(self.denominator.clone())
            .position(|place| place == '0')
            .map_or(self.denominator.end, |at| self.denominator.start + at);
        let mut right = Places::new(rest, self.denominator.end - first_zero, None);

        // The digits that a written denominator left over: 1/12 is `1/8 20` in `?/8 0`.
        let mut behind = self.tokens[self.denominator.start]
            .written_denominator()
            .and_then(|written| bottom.get(written.to_string().len()..))
            .filter(|_| self.fixed_denominator().is_none())
            .unwrap_or_default()
            .chars();

        for (index, token) in self.tokens.iter().enumerate().skip(self.numerator.start) {
            if let Some(written) = token.written_denominator() {
                self.write_denominator(written, &bottom, text);
                continue;
            }
            let Some(placeholder) = token.placeholder() else {
                text.push_str(token.literal());
                continue;
            };

            if index < self.numerator.end {
                top_places.write(placeholder, text);
            } else if placeholder == '#' && missing > 0 {
                missing -= 1;
            } else if index < first_zero {
                text.extend(left_digits.next().or_else(|| padding(placeholder)));
            } else if index < self.denominator.end {
                right.write(placeholder, text);
            } else if placeholder == '?' {
                text.extend(behind.next().or(Some(' ')));
            } else {
                // Behind the fraction, a `#` shows 0 too.
                text.extend(behind.by_ref());
                text.push('0');
            }
        }
    }
}

fn push_spaces(text: &mut String, count: usize) {
    text.extend(std::iter::repeat_n(' ', count));
}
