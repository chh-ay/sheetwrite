//! Decimal digits of a double without the float formatting of `core::fmt`.
//!
//! The engine needs these decimal views of a number: its leading digits
//! rounded to a fixed count (Excel's 15 significant digits), the shortest
//! digits that read back as the same double (formula text and search), and,
//! in the full engine, a fixed number of decimals (BAHTTEXT). Each gives
//! exactly what `format!("{:.14e}")`, `f64::to_string` and
//! `format!("{:.2}")` give, without linking the Grisu and Dragon code that
//! `core` uses for them.
//!
//! Every result comes from exact integer arithmetic: the number is
//! `mantissa × 2^binary_exponent`, and scaling it by `10^places` gives an
//! integer part (the truncated digits) and a remainder that decides the
//! rounding. Magnitudes from about `1e-11` to `1e19` fit in 128-bit integers;
//! the rest use a small fixed-width big integer.

use std::cmp::Ordering;

use crate::convert::usize_from_u32;

/// Significant digits the shortest form can need: 17 identify every double.
const MAX_DIGITS: u32 = 17;
/// Excel keeps 15 significant digits; a number that reads back from 15 or
/// fewer digits needs no longer form.
const EXCEL_DIGITS: u32 = 15;
const MANTISSA_BITS: u32 = 52;
const EXPONENT_MASK: u64 = 0x7ff;
/// `binary_exponent` of a subnormal number, and the offset from the stored
/// exponent of a normal one.
const SUBNORMAL_EXPONENT: i32 = -1074;
const EXPONENT_BIAS: i32 = 1075;
/// `floor(n × log10(2))` is `(n × LOG10_2_NUMERATOR) >> LOG10_2_SHIFT` for
/// every binary exponent of a double, give or take one.
const LOG10_2_NUMERATOR: i32 = 78_913;
const LOG10_2_SHIFT: u32 = 18;
/// Remainders and gaps are doubled or quadrupled, so 128-bit values keep
/// this many spare high bits.
const SMALL_HEADROOM_BITS: u32 = 3;
/// The largest power of five below 2^64.
const MAX_FIVE_POWER: u32 = 27;
/// Doubles below `2^53` that have no fraction are exactly their integer.
const EXACT_INTEGER_LIMIT: f64 = (1u64 << f64::MANTISSA_DIGITS) as f64;
/// Big integer width: the largest value, the denominator `2^1074` of a
/// subnormal number at a few fixed decimals times the division shift, stays
/// below 1,150 bits.
const BIG_LIMBS: usize = 40;
/// The truncated digits fit in 64 bits, one quotient bit per division step.
const QUOTIENT_BITS: u32 = 64;
/// Number texts up to this length stay on the stack: every number from
/// about `1e-12` to `1e30` with its sign. Longer texts move to the heap.
const SHORT_TEXT_CAPACITY: usize = 32;
/// The most decimals `fixed_text` writes: a number with a fraction is below
/// 2^52, so its scaled digits stay below 2^64.
#[cfg(feature = "analysis")]
const MAX_FIXED_PLACES: u32 = 3;
/// Whole numbers below this convert to `u64` exactly.
#[cfg(feature = "analysis")]
const U64_LIMIT: f64 = u64::MAX as f64;
/// Decimal digits of the largest `u64`.
#[cfg(feature = "analysis")]
const U64_DIGITS: usize = u64::MAX.ilog10() as usize + 1;

/// The leading decimal digits of a positive number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Digits {
    /// The digits as an integer, without trailing zeros.
    pub(crate) digits: u64,
    /// The power of ten of the first digit: the number is `d.ddd × 10^exponent`.
    pub(crate) exponent: i32,
}

impl Digits {
    /// Removes trailing zeros, and moves a carry past the last place (`999`
    /// rounded up to `1000`) into the exponent.
    fn new(mut digits: u64, count: u32, mut exponent: i32) -> Self {
        if digits == 10u64.pow(count) {
            exponent += 1;
        }
        // Large steps first: each division is a slow 64-bit divide.
        for factor in [100_000_000, 10_000, 100, 10] {
            while digits.is_multiple_of(factor) {
                digits /= factor;
            }
        }
        Self { digits, exponent }
    }
}

/// Powers of ten that a double holds exactly, up to the most decimals
/// [`short_decimal`] tries.
const EXACT_POWERS_OF_TEN: [f64; 16] = [
    1.0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
];
/// [`short_decimal`] reads numbers of at most this many digits.
const SHORT_DECIMAL_LIMIT: f64 = 1e15;
/// Decimal digits that a `u32` half of a short decimal holds.
const HALF_DIGITS: u32 = 8;
const HALF_SCALE: u64 = 100_000_000;

/// A number (positive, finite, not zero) as `n / 10^d` with `n` below 2^53
/// and its shortest digits: a whole number (`d` is 0) or a
/// [`short_decimal`]. `None` for any other number. A whole number below
/// 2^53 differs from every other number of as few digits by at least 1,
/// more than the gap to its neighbours: its digits are its shortest form.
#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a whole number below 2^53, which `u64` holds exactly"
)]
fn plain_decimal(number: f64) -> Option<(u64, u32)> {
    if number < EXACT_INTEGER_LIMIT && number.fract() == 0.0 {
        return Some((number as u64, 0));
    }
    short_decimal(number)
}

/// [`shortest_digits`] of a number that [`plain_decimal`] reads.
fn plain_decimal_digits(number: f64) -> Option<Digits> {
    let (integer, places) = plain_decimal(number)?;
    let count = integer.ilog10() + 1;
    let leading_place = i32::try_from(count).ok()? - i32::try_from(places).ok()? - 1;
    Some(Digits::new(integer, count, leading_place))
}

/// A number (positive, finite, not a whole number) as `n / 10^d`, for an
/// integer `n` below 10^15 and `d` from 1 to 15, as typed and computed
/// spreadsheet numbers mostly are; `None` for any other number. `n` has no
/// trailing zero, and its digits with the point `d` places from the right
/// are the number's shortest digits.
///
/// The fewest decimals `d` whose nearest integer `n` to `number × 10^d`
/// reads back as `number` give the shortest digits: each further decimal
/// adds a digit, and the leading digit's place is the number's. `n` and
/// `10^d` are exact doubles, so `n / 10^d` rounds as reading the decimal
/// text does. Below 10^15 the gap between doubles is under a fifth of a
/// unit in the last place of `n`, so no other integer reads back as the
/// same number, and the product `number × 10^d` errs by less than that, so
/// rounding it finds `n`.
#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the scaled number is a whole number from 1 to 10^15, which `u64` holds exactly"
)]
fn short_decimal(number: f64) -> Option<(u64, u32)> {
    if number >= SHORT_DECIMAL_LIMIT {
        return None;
    }
    for (places, &power) in (1u32..).zip(&EXACT_POWERS_OF_TEN[1..]) {
        // Ties to even is one WebAssembly instruction; a valid product lies
        // within a fifth of `n`, so the tie rule never decides.
        let scaled = (number * power).round_ties_even();
        if scaled >= SHORT_DECIMAL_LIMIT {
            return None;
        }
        // A trailing zero would have read back one decimal earlier.
        if scaled / power == number {
            return Some((scaled as u64, places));
        }
    }
    None
}

/// Writes `value`, below 10^16, as decimal digits ending at the end of
/// `text`, at least `min_count` of them (leading zeros), and returns them.
/// Each half of eight digits is a `u32`, whose division by ten WebAssembly
/// runs as a multiplication; a `u64` division is a slow instruction there.
#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "each half is below 10^8, and each digit below 10"
)]
fn write_short_integer(value: u64, min_count: usize, text: &mut [u8; 16]) -> &[u8] {
    let (high, low) = if value < HALF_SCALE {
        (0, value as u32)
    } else {
        (
            value.div_euclid(HALF_SCALE) as u32,
            value.rem_euclid(HALF_SCALE) as u32,
        )
    };
    let mut start = text.len();
    for (mut half, last) in [(low, high == 0), (high, true)] {
        for _ in 0..HALF_DIGITS {
            start -= 1;
            text[start] = b'0' + (half % 10) as u8;
            half /= 10;
            if half == 0 && last && text.len() - start >= min_count {
                return &text[start..];
            }
        }
    }
    &text[start..]
}

/// `number` (positive, finite, not zero) rounded to `count` significant
/// digits, half to even on the exact binary value: the digits that
/// `format!("{:.*e}", count - 1, number)` writes.
pub(crate) fn rounded_digits(number: f64, count: u32) -> Digits {
    let binary = Binary::of(number);
    let scaled = Scaled::of(&binary, count, binary.exponent_guess());
    let digits = scaled.digits + u64::from(rounds_up(scaled.rounding.half, scaled.digits));
    Digits::new(digits, count, scaled.exponent)
}

/// Half to even: a remainder above half a unit rounds up, and exactly half
/// rounds up only an odd last digit.
fn rounds_up(half: Ordering, digits: u64) -> bool {
    half == Ordering::Greater || (half == Ordering::Equal && digits % 2 == 1)
}

/// `number` (finite, not negative) with `places` decimals, at most
/// `MAX_FIXED_PLACES`, rounded half to even on the exact binary value: the
/// text `format!("{number:.places$}")` writes.
#[cfg(feature = "analysis")]
pub(crate) fn fixed_text(number: f64, places: u32) -> String {
    debug_assert!(places <= MAX_FIXED_PLACES, "{places} decimal places");
    let place_count = places as usize;
    let mut text = String::new();
    if number.fract() == 0.0 {
        push_integer(number, &mut text);
        if place_count > 0 {
            text.push('.');
            text.extend(std::iter::repeat_n('0', place_count));
        }
        return text;
    }

    // `MAX_FIXED_PLACES` keeps the scaled digits below 2^64.
    let (digits, [half, ..]) = scale(&Binary::of(number), place_count as i32);
    let rounded_digits = digits as u64 + u64::from(rounds_up(half, digits as u64));
    let mut buffer = [0; U64_DIGITS];
    let digit_text = write_integer(rounded_digits, &mut buffer);
    let integer_len = digit_text.len().saturating_sub(place_count);
    if integer_len == 0 {
        text.push('0');
    }
    push_ascii(&mut text, &digit_text[..integer_len]);
    if place_count > 0 {
        text.push('.');
        text.extend(std::iter::repeat_n(
            '0',
            place_count - (digit_text.len() - integer_len),
        ));
        push_ascii(&mut text, &digit_text[integer_len..]);
    }
    text
}

/// The decimal digits of a whole number (finite, not negative).
#[cfg(feature = "analysis")]
fn push_integer(number: f64, text: &mut String) {
    if number < U64_LIMIT {
        let mut buffer = [0; U64_DIGITS];
        push_ascii(text, write_integer(number as u64, &mut buffer));
        return;
    }

    // A whole number from 2^64 up has a binary exponent above zero.
    let binary = Binary::of(number);
    let mut value = Big::from(binary.mantissa);
    value.mul_pow(2, binary.binary_exponent as u32);
    let mut digits = Vec::new();
    while !value.is_zero() {
        digits.push(b'0' + value.div_small(10) as u8);
    }
    digits.reverse();
    push_ascii(text, &digits);
}

#[cfg(feature = "analysis")]
fn push_ascii(text: &mut String, digits: &[u8]) {
    text.extend(digits.iter().map(|&digit| char::from(digit)));
}

/// The fewest significant digits that read back as `number` (positive,
/// finite, not zero), and of those the closest, halfway rounding up: the
/// digits that `f64::to_string` writes.
pub(crate) fn shortest_digits(number: f64) -> Digits {
    if let Some(digits) = plain_decimal_digits(number) {
        return digits;
    }

    let binary = Binary::of(number);
    if number >= f64::MIN_POSITIVE {
        if let Some(digits) = shortest_from_one_scaling(&binary) {
            return digits;
        }
    }

    // Around a normal number the gap between doubles is under a quarter of a
    // 15-digit step, so a shorter form that reads back is the 15-digit one
    // without its trailing zeros. A subnormal number has fewer significant
    // bits and is searched from one digit.
    let first_count = if number >= f64::MIN_POSITIVE {
        EXCEL_DIGITS
    } else {
        1
    };
    let mut exponent = binary.exponent_guess();
    for count in first_count..=MAX_DIGITS {
        let scaled = Scaled::of(&binary, count, exponent);
        exponent = scaled.exponent;
        if let Some(round_up) = scaled.rounding.round_up() {
            return Digits::new(scaled.digits + u64::from(round_up), count, scaled.exponent);
        }
    }
    unreachable!("17 significant digits read back as every double")
}

/// Where the dropped digits of a shortest-form candidate sit, and which of
/// its two neighbours read back as the number.
struct Rounding {
    /// The remainder against half a unit of the last kept digit.
    half: Ordering,
    /// The truncated digits read back as the number.
    below_fits: bool,
    /// The truncated digits plus one unit read back as the number.
    above_fits: bool,
}

impl Rounding {
    /// Whether the shortest form at one digit count rounds the truncated
    /// digits up: when both candidates read back, the closer one, halfway
    /// rounding up; `None` when neither reads back.
    fn round_up(&self) -> Option<bool> {
        match (self.below_fits, self.above_fits) {
            (true, true) => Some(self.half != Ordering::Less),
            (below, above) if below || above => Some(above),
            _ => None,
        }
    }
}

/// The shortest digits of a normal number from a single scaling to 17
/// digits, when that scaling has a power-of-two denominator and fits 128
/// bits (numbers from about `1e-11` to `1e16`). The 15- and 16-digit
/// candidates are the 17 digits without their last two or one digits, and
/// every distance is measured on the same scale, so the number is scaled
/// once instead of once per digit count. `None` leaves the number to the
/// per-count search.
fn shortest_from_one_scaling(binary: &Binary) -> Option<Digits> {
    let mut exponent = binary.exponent_guess();
    let (numerator, gap, twos_down) = loop {
        let powers = Powers::of(binary, MAX_DIGITS as i32 - 1 - exponent);
        if powers.fives_down != 0 {
            return None;
        }
        let fives = u128::from(five_power(powers.fives_up)?);
        let numerator = shifted(fives * u128::from(binary.mantissa), powers.twos_up)?;
        // The denominator `2^twos_down` keeps the same headroom.
        shifted(1, powers.twos_down)?;
        match digit_count_order(numerator >> powers.twos_down, MAX_DIGITS) {
            Ordering::Greater => exponent += 1,
            Ordering::Less => exponent -= 1,
            Ordering::Equal => {
                break (numerator, shifted(fives, powers.twos_up)?, powers.twos_down)
            }
        }
    };

    // On a scale of twice the denominator, the number is `twice`, half the
    // gap to either neighbour is `gap`, and one unit of the last kept digit
    // is `10^dropped` such steps.
    let twice = numerator << 1;
    let seventeen = (numerator >> twos_down) as u64;
    for dropped in (0..=MAX_DIGITS - EXCEL_DIGITS).rev() {
        let step = 10u64.pow(dropped);
        let below = seventeen.div_euclid(step);
        let unit = u128::from(step) << (twos_down + 1);
        let below_distance = twice - (u128::from(below * step) << (twos_down + 1));
        let above_distance = unit - below_distance;
        let half = below_distance.cmp(&(unit >> 1));
        let lower_reach = if binary.narrow_below {
            below_distance << 1
        } else {
            below_distance
        };
        let rounding = Rounding {
            half,
            below_fits: fits(lower_reach.cmp(&gap), binary.inclusive),
            above_fits: fits(above_distance.cmp(&gap), binary.inclusive),
        };
        if let Some(round_up) = rounding.round_up() {
            return Some(Digits::new(
                below + u64::from(round_up),
                MAX_DIGITS - dropped,
                exponent,
            ));
        }
    }
    None
}

/// Whether `digits` has too many (`Greater`) or too few (`Less`) digits for
/// `count`.
fn digit_count_order(digits: u128, count: u32) -> Ordering {
    if digits >= u128::from(10u64.pow(count)) {
        Ordering::Greater
    } else if digits < u128::from(10u64.pow(count - 1)) {
        Ordering::Less
    } else {
        Ordering::Equal
    }
}

/// Text of a number as `f64::to_string` writes it: plain decimal notation
/// with the shortest digits, `-` for a negative number or zero, `inf` and
/// `NaN`. A short text stays on the stack.
pub(crate) enum NumberText {
    Short {
        bytes: [u8; SHORT_TEXT_CAPACITY],
        len: usize,
    },
    Long(String),
}

impl NumberText {
    pub(crate) fn of(number: f64) -> Self {
        if number != 0.0 {
            if let Some((integer, places)) = plain_decimal(number.abs()) {
                return Self::decimal(integer, places, number.is_sign_negative());
            }
        }
        let mut text = Self::Short {
            bytes: [0; SHORT_TEXT_CAPACITY],
            len: 0,
        };

        if number.is_nan() {
            text.push(b"NaN");
            return text;
        }
        if number.is_sign_negative() {
            text.push(b"-");
        }
        if number.is_infinite() {
            text.push(b"inf");
        } else if number == 0.0 {
            text.push(b"0");
        } else {
            text.push_plain(shortest_digits(number.abs()));
        }
        text
    }

    /// `integer` (below 10^16) with a point `places` digits from the right
    /// and a zero before the point when the integer has no more digits than
    /// that, after a `-` when `negative`. At most 18 bytes, written byte by
    /// byte into the stack buffer.
    fn decimal(integer: u64, decimals: u32, negative: bool) -> Self {
        let places = usize_from_u32(decimals);
        let mut digits = [0; 16];
        let written = write_short_integer(integer, places + 1, &mut digits);
        let point = written.len() - places;
        let mut bytes = [0; SHORT_TEXT_CAPACITY];
        let mut length = usize::from(negative);
        bytes[0] = b'-';
        for (index, &digit) in written.iter().enumerate() {
            if index == point {
                bytes[length] = b'.';
                length += 1;
            }
            bytes[length] = digit;
            length += 1;
        }
        Self::Short { bytes, len: length }
    }

    pub(crate) fn as_str(&self) -> &str {
        match self {
            Self::Short { bytes, len: length } => ascii(&bytes[..*length]),
            Self::Long(text) => text,
        }
    }

    /// `0.000ddd`, `dd.ddd` or `ddd000`, by where the decimal point falls.
    fn push_plain(&mut self, digits: Digits) {
        let mut buffer = [0; MAX_DIGITS as usize];
        let text = write_integer(digits.digits, &mut buffer);
        let point = digits.exponent + 1;
        match usize::try_from(point) {
            Ok(0) | Err(_) => {
                self.push(b"0.");
                self.push_zeros(point.unsigned_abs() as usize);
                self.push(text);
            }
            Ok(whole_digits) if whole_digits < text.len() => {
                self.push(&text[..whole_digits]);
                self.push(b".");
                self.push(&text[whole_digits..]);
            }
            Ok(whole_digits) => {
                self.push(text);
                self.push_zeros(whole_digits - text.len());
            }
        }
    }

    /// Appends ASCII bytes, moving the text to the heap when it outgrows the
    /// stack buffer.
    fn push(&mut self, more: &[u8]) {
        match self {
            Self::Short { bytes, len: length } if *length + more.len() <= SHORT_TEXT_CAPACITY => {
                bytes[*length..*length + more.len()].copy_from_slice(more);
                *length += more.len();
            }
            Self::Short { bytes, len: length } => {
                let mut text = String::from(ascii(&bytes[..*length]));
                text.push_str(ascii(more));
                *self = Self::Long(text);
            }
            Self::Long(text) => text.push_str(ascii(more)),
        }
    }

    fn push_zeros(&mut self, count: usize) {
        const ZEROS: [u8; SHORT_TEXT_CAPACITY] = [b'0'; SHORT_TEXT_CAPACITY];
        let mut left = count;
        while left > 0 {
            let chunk = left.min(ZEROS.len());
            self.push(&ZEROS[..chunk]);
            left -= chunk;
        }
    }
}

fn ascii(bytes: &[u8]) -> &str {
    // Number text is ASCII, so it is always UTF-8 and the default never shows.
    std::str::from_utf8(bytes).unwrap_or_default()
}

/// Writes the decimal digits of `value` at the end of `text` and returns them.
fn write_integer(mut value: u64, text: &mut [u8]) -> &[u8] {
    let mut start = text.len();
    loop {
        start -= 1;
        text[start] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            return &text[start..];
        }
    }
}

/// A number scaled by a power of ten so that its integer part has `count`
/// digits, and where the remainder after that integer part sits.
struct Scaled {
    /// The integer part: the leading `count` digits, truncated.
    digits: u64,
    /// The power of ten of the first digit.
    exponent: i32,
    /// Where the remainder sits, and which neighbours read back.
    rounding: Rounding,
}

/// The double as `mantissa × 2^binary_exponent` and the range of numbers
/// that read back as it.
struct Binary {
    mantissa: u64,
    binary_exponent: i32,
    /// The gap to the next lower double is half the gap to the next higher
    /// one, as it is for a power of two.
    narrow_below: bool,
    /// A number exactly halfway to a neighbour reads back as an even mantissa.
    inclusive: bool,
}

impl Binary {
    const fn of(number: f64) -> Self {
        let bits = number.to_bits();
        let stored_exponent = ((bits >> MANTISSA_BITS) & EXPONENT_MASK) as i32;
        let fraction = bits & ((1 << MANTISSA_BITS) - 1);
        let (mantissa, binary_exponent) = if stored_exponent == 0 {
            (fraction, SUBNORMAL_EXPONENT)
        } else {
            (
                fraction | 1 << MANTISSA_BITS,
                stored_exponent - EXPONENT_BIAS,
            )
        };
        Self {
            mantissa,
            binary_exponent,
            // As `core` decodes it, the smallest normal number counts too.
            narrow_below: stored_exponent != 0 && fraction == 0,
            inclusive: mantissa % 2 == 0,
        }
    }

    /// The power of ten of the first digit, `floor(log2 × log10(2))`, which
    /// is the right one or one too small.
    const fn exponent_guess(&self) -> i32 {
        let binary_log =
            (u64::BITS - 1 - self.mantissa.leading_zeros()) as i32 + self.binary_exponent;
        (binary_log * LOG10_2_NUMERATOR) >> LOG10_2_SHIFT
    }
}

impl Scaled {
    /// `exponent` is a guess for the power of ten of the number's first
    /// digit; the scaling corrects it.
    fn of(binary: &Binary, count: u32, mut exponent: i32) -> Self {
        loop {
            let places = count as i32 - 1 - exponent;
            let (digits, comparisons) = scale(binary, places);
            match digit_count_order(digits, count) {
                Ordering::Greater => exponent += 1,
                Ordering::Less => exponent -= 1,
                Ordering::Equal => {
                    let [half, below, above] = comparisons;
                    return Self {
                        digits: digits as u64,
                        exponent,
                        rounding: Rounding {
                            half,
                            below_fits: fits(below, binary.inclusive),
                            above_fits: fits(above, binary.inclusive),
                        },
                    };
                }
            }
        }
    }
}

fn fits(distance_to_gap: Ordering, inclusive: bool) -> bool {
    distance_to_gap == Ordering::Less || (inclusive && distance_to_gap == Ordering::Equal)
}

/// The scaled number's integer part, and its remainder compared with half a
/// unit, with half the gap below and with half the gap above.
type Scale = (u128, [Ordering; 3]);

/// `number × 10^places` as the exact ratio
/// `mantissa × 5^fives_up × 2^twos_up / (5^fives_down × 2^twos_down)`:
/// `10^places` is `5^places × 2^places`, and its powers of two cancel
/// against the binary exponent first. The gap to the next double on the same
/// scale is the numerator without the mantissa.
struct Powers {
    fives_up: u32,
    fives_down: u32,
    twos_up: u32,
    twos_down: u32,
}

impl Powers {
    fn of(binary: &Binary, places: i32) -> Self {
        let twos = binary.binary_exponent + places;
        Self {
            fives_up: places.max(0) as u32,
            fives_down: (-places).max(0) as u32,
            twos_up: twos.max(0) as u32,
            twos_down: (-twos).max(0) as u32,
        }
    }
}

/// `number × 10^places`: its integer part and where the remainder sits.
fn scale(binary: &Binary, places: i32) -> Scale {
    scale_small(binary, places).unwrap_or_else(|| scale_big(binary, places))
}

/// `5^exponent` when it fits 64 bits, by plain multiplications (a checked
/// 64-bit multiplication is a 128-bit library call in WebAssembly).
fn five_power(exponent: u32) -> Option<u64> {
    (exponent <= MAX_FIVE_POWER).then(|| (0..exponent).fold(1, |power, _| power * 5))
}

/// The 128-bit path: a power-of-two denominator, or a numerator and
/// denominator below 2^64. Powers of five up to `5^27` fit 64 bits, so the
/// only wide multiplication is the mantissa times one of them.
fn scale_small(binary: &Binary, places: i32) -> Option<Scale> {
    let powers = Powers::of(binary, places);
    let fives_up = u128::from(five_power(powers.fives_up)?);
    let fives_down = u128::from(five_power(powers.fives_down)?);
    let gap = shifted(fives_up, powers.twos_up)?;
    let denominator = shifted(fives_down, powers.twos_down)?;
    let numerator = shifted(fives_up * u128::from(binary.mantissa), powers.twos_up)?;

    let (digits, remainder) = if powers.fives_down == 0 {
        (numerator >> powers.twos_down, numerator & (denominator - 1))
    } else {
        let small_numerator = u64::try_from(numerator).ok()?;
        let small_denominator = u64::try_from(denominator).ok()?;
        (
            u128::from(small_numerator.div_euclid(small_denominator)),
            u128::from(small_numerator % small_denominator),
        )
    };

    let twice = remainder << 1;
    let below = if binary.narrow_below {
        twice << 1
    } else {
        twice
    };
    let above = (denominator - remainder) << 1;
    Some((
        digits,
        [twice.cmp(&denominator), below.cmp(&gap), above.cmp(&gap)],
    ))
}

/// `value << shift`, when the result keeps `SMALL_HEADROOM_BITS` spare high
/// bits.
fn shifted(value: u128, shift: u32) -> Option<u128> {
    (value.leading_zeros() >= shift.saturating_add(SMALL_HEADROOM_BITS)).then(|| value << shift)
}

/// The big-integer path for magnitudes outside the 128-bit range. The
/// quotient comes one bit at a time against a denominator shifted left by
/// `QUOTIENT_BITS - 1`, so the remainder, the denominator and the gap all
/// carry that shift when they are compared.
#[inline(never)]
fn scale_big(binary: &Binary, places: i32) -> Scale {
    let powers = Powers::of(binary, places);
    let mut gap = Big::from(1);
    gap.mul_pow(5, powers.fives_up);
    gap.mul_pow(2, powers.twos_up + QUOTIENT_BITS - 1);
    let mut denominator = Big::from(1);
    denominator.mul_pow(5, powers.fives_down);
    denominator.mul_pow(2, powers.twos_down + QUOTIENT_BITS - 1);
    let mut remainder = Big::from(binary.mantissa);
    remainder.mul_pow(5, powers.fives_up);
    remainder.mul_pow(2, powers.twos_up);

    let mut digits = 0u128;
    for bit in (0..QUOTIENT_BITS).rev() {
        digits <<= 1;
        if remainder.cmp(&denominator) != Ordering::Less {
            remainder.sub(&denominator);
            digits |= 1;
        }
        if bit > 0 {
            remainder.mul_pow(2, 1);
        }
    }

    let mut twice = remainder;
    twice.mul_pow(2, 1);
    let mut below = twice;
    below.mul_pow(2, u32::from(binary.narrow_below));
    let mut above = denominator;
    above.sub(&remainder);
    above.mul_pow(2, 1);
    (
        digits,
        [twice.cmp(&denominator), below.cmp(&gap), above.cmp(&gap)],
    )
}

/// An unsigned integer of `BIG_LIMBS` 32-bit limbs, least significant first.
/// Limbs from `len` up are zero, so every loop stops at the used limbs.
#[derive(Clone, Copy)]
struct Big {
    limbs: [u32; BIG_LIMBS],
    len: usize,
}

impl Big {
    const fn from(value: u64) -> Self {
        let mut limbs = [0; BIG_LIMBS];
        limbs[0] = value as u32;
        limbs[1] = (value >> 32) as u32;
        Self { limbs, len: 2 }
    }

    /// Multiplies by `base^exponent`, in factors that fit 32 bits.
    #[inline(never)]
    fn mul_pow(&mut self, base: u32, mut exponent: u32) {
        let largest_step = u32::MAX.ilog(base);
        while exponent > 0 {
            let step = exponent.min(largest_step);
            let factor = u64::from(base.pow(step));
            let mut carry = 0;
            for limb in &mut self.limbs[..self.len] {
                let product = u64::from(*limb) * factor + carry;
                *limb = product as u32;
                carry = product >> 32;
            }
            if carry > 0 {
                self.limbs[self.len] = carry as u32;
                self.len += 1;
            }
            exponent -= step;
        }
    }

    /// Subtracts `other`, which is not larger.
    fn sub(&mut self, other: &Self) {
        let length = self.len.max(other.len);
        let mut borrow = false;
        for (limb, &subtrahend) in self.limbs[..length].iter_mut().zip(&other.limbs[..length]) {
            let (difference, first) = limb.overflowing_sub(subtrahend);
            let (borrowed, second) = difference.overflowing_sub(u32::from(borrow));
            *limb = borrowed;
            borrow = first || second;
        }
        self.len = length;
    }

    fn cmp(&self, other: &Self) -> Ordering {
        let length = self.len.max(other.len);
        self.limbs[..length]
            .iter()
            .rev()
            .cmp(other.limbs[..length].iter().rev())
    }

    #[cfg(feature = "analysis")]
    fn is_zero(&self) -> bool {
        self.limbs[..self.len].iter().all(|&limb| limb == 0)
    }

    /// Divides by `divisor` and returns the remainder.
    #[cfg(feature = "analysis")]
    fn div_small(&mut self, divisor: u32) -> u32 {
        let wide_divisor = u64::from(divisor);
        let mut remainder = 0;
        for limb in self.limbs[..self.len].iter_mut().rev() {
            let value = (remainder << 32) | u64::from(*limb);
            *limb = value.div_euclid(wide_divisor) as u32;
            remainder = value % wide_divisor;
        }
        remainder as u32
    }
}

#[cfg(all(test, feature = "analysis"))]
#[path = "float_text_tests.rs"]
mod tests;
