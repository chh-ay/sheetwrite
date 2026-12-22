use crate::number_conversion::flush_subnormal;

/// Excel reads the digits after these as zeros: `9007199254740993` is
/// 9007199254740990.
const EXCEL_SIGNIFICANT_DIGITS: usize = 15;

/// A decimal by what Excel can hold of it, for rules that tell zero from a
/// number that only becomes zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ExcelDecimal {
    /// Also a number too small for an `f64`, such as `1E-400`.
    Zero,
    /// Excel holds 0 for it; the number is what the text says.
    TooSmall(f64),
    Number(f64),
}

impl ExcelDecimal {
    /// `None` for the same texts as [`excel_decimal`].
    #[inline]
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        finite_decimal(text).map(|number| {
            if number == 0.0 {
                Self::Zero
            } else if number.abs() < f64::MIN_POSITIVE {
                Self::TooSmall(number)
            } else {
                Self::Number(number)
            }
        })
    }
}

/// The number Excel holds for a decimal such as `-1.5E3`. `None` when the text
/// is no decimal or the number is too large for an `f64`.
#[inline]
#[must_use]
pub fn excel_decimal(text: &str) -> Option<f64> {
    finite_decimal(text).map(flush_subnormal)
}

/// Rust also parses `inf` and `nan`, and `1E400` as infinity; none is a number
/// to Excel. Allocates only for more than 15 significant digits.
fn finite_decimal(text: &str) -> Option<f64> {
    let parsed = match digits_past_fifteenth(text) {
        None => text.parse::<f64>(),
        Some(cut) => truncated_digits(text, cut).parse::<f64>(),
    };
    parsed.ok().filter(|number| number.is_finite())
}

/// Where the 16th significant digit of `text`'s mantissa starts, if it has one.
fn digits_past_fifteenth(text: &str) -> Option<usize> {
    let mut significant = 0;
    for (index, byte) in text.bytes().enumerate() {
        let counts = match byte {
            b'1'..=b'9' => true,
            b'0' => significant > 0,
            b'e' | b'E' => return None,
            _ => false,
        };
        if counts {
            if significant == EXCEL_SIGNIFICANT_DIGITS {
                return Some(index);
            }
            significant += 1;
        }
    }
    None
}

/// `text` with every mantissa digit from byte `cut` on read as `0`.
#[cold]
#[inline(never)]
fn truncated_digits(text: &str, cut: usize) -> String {
    let mut in_mantissa = true;
    text.char_indices()
        .map(|(index, character)| {
            in_mantissa &= !matches!(character, 'e' | 'E');
            if in_mantissa && index >= cut && character.is_ascii_digit() {
                '0'
            } else {
                character
            }
        })
        .collect()
}
