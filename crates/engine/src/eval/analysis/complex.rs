//! Complex numbers in Excel's text form, such as `3+4i` or `-2.5j`:
//! `COMPLEX` and the `IM*` functions.
//!
//! Each part of a result is written with 15 significant digits, as Excel
//! writes numbers as text. A result uses the suffix of its arguments, or `i`
//! when no argument has one.

use super::super::functions::{require_arity, text_arg, FuncAccumulator};
use super::super::lift::ValueArgs;
use super::super::number_format::general_text;
use super::super::value::number_from_text;
use super::arguments::number_arg;
use crate::types::{EvalResult, FormulaError, FormulaResult, Value, MAX_FUNCTION_ARGS};

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    COMPLEX,
    IMABS,
    IMAGINARY,
    IMARGUMENT,
    IMCONJUGATE,
    IMCOS,
    IMCOSH,
    IMCOT,
    IMCSC,
    IMCSCH,
    IMDIV,
    IMEXP,
    IMLN,
    IMLOG10,
    IMLOG2,
    IMPOWER,
    IMPRODUCT,
    IMREAL,
    IMSEC,
    IMSECH,
    IMSIN,
    IMSINH,
    IMSQRT,
    IMSUB,
    IMSUM,
    IMTAN,
}

/// IMPRODUCT and IMSUM tell an empty cell from an argument left empty. See
/// [`super::Family::reference_cells`].
pub(crate) const fn reads_cells_as_references(function: Function) -> bool {
    matches!(function, Function::IMPRODUCT | Function::IMSUM)
}

/// The arguments of `function` that take one value: every argument, except
/// those of IMPRODUCT and IMSUM, which take ranges and arrays. Every one
/// came from the Analysis ToolPak, so a range there is refused.
pub(super) const fn value_args(function: Function) -> ValueArgs {
    match function {
        Function::IMPRODUCT | Function::IMSUM => ValueArgs::NONE.of_tool_pak(),
        Function::COMPLEX
        | Function::IMABS
        | Function::IMAGINARY
        | Function::IMARGUMENT
        | Function::IMCONJUGATE
        | Function::IMCOS
        | Function::IMCOSH
        | Function::IMCOT
        | Function::IMCSC
        | Function::IMCSCH
        | Function::IMDIV
        | Function::IMEXP
        | Function::IMLN
        | Function::IMLOG10
        | Function::IMLOG2
        | Function::IMPOWER
        | Function::IMREAL
        | Function::IMSEC
        | Function::IMSECH
        | Function::IMSIN
        | Function::IMSINH
        | Function::IMSQRT
        | Function::IMSUB
        | Function::IMTAN => ValueArgs::ALL.of_tool_pak(),
    }
}

const DEFAULT_SUFFIX: char = 'i';

#[derive(Clone, Copy, Debug, PartialEq)]
struct Complex {
    re: f64,
    im: f64,
}

impl Complex {
    const ZERO: Self = Self { re: 0.0, im: 0.0 };
    const ONE: Self = Self { re: 1.0, im: 0.0 };

    const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    fn is_zero(self) -> bool {
        self.re == 0.0 && self.im == 0.0
    }

    /// sqrt(re^2 + im^2). The engine already carries `sqrt`, while `hypot`
    /// would add its own routine. A sum of squares that overflows (a part
    /// above about 1E154) or leaves the normal doubles (parts below about
    /// 1E-154) is computed again from the parts divided by the larger one.
    fn modulus(self) -> f64 {
        let squares = self.re * self.re + self.im * self.im;
        if squares.is_finite() && (squares >= f64::MIN_POSITIVE || self.is_zero()) {
            return squares.sqrt();
        }
        self.scaled_modulus()
    }

    #[cold]
    #[inline(never)]
    fn scaled_modulus(self) -> f64 {
        let scale = self.re.abs().max(self.im.abs());
        if !scale.is_finite() {
            return scale;
        }
        let (re, im) = (self.re / scale, self.im / scale);
        scale * (re * re + im * im).sqrt()
    }

    fn argument(self) -> f64 {
        self.im.atan2(self.re)
    }

    fn add(self, other: Self) -> Self {
        Self::new(self.re + other.re, self.im + other.im)
    }

    fn subtract(self, other: Self) -> Self {
        Self::new(self.re - other.re, self.im - other.im)
    }

    fn multiply(self, other: Self) -> Self {
        Self::new(
            self.re * other.re - self.im * other.im,
            self.re * other.im + self.im * other.re,
        )
    }

    fn divide(self, divisor: Self) -> Result<Self, FormulaError> {
        let scale = divisor.re * divisor.re + divisor.im * divisor.im;

        if scale == 0.0 {
            return Err(FormulaError::Num);
        }

        Ok(Self::new(
            (self.re * divisor.re + self.im * divisor.im) / scale,
            (self.im * divisor.re - self.re * divisor.im) / scale,
        ))
    }

    fn reciprocal(self) -> Result<Self, FormulaError> {
        Self::ONE.divide(self)
    }

    fn from_polar(modulus: f64, angle: f64) -> Self {
        Self::new(modulus * angle.cos(), modulus * angle.sin())
    }

    fn exp(self) -> Self {
        Self::from_polar(self.re.exp(), self.im)
    }

    fn ln(self) -> Result<Self, FormulaError> {
        if self.is_zero() {
            return Err(FormulaError::Num);
        }

        Ok(Self::new(self.modulus().ln(), self.argument()))
    }

    /// sin(a + bi) = sin a cosh b + i cos a sinh b.
    fn sin(self) -> Self {
        let (sinh, cosh) = hyperbolic(self.im);

        Self::new(self.re.sin() * cosh, self.re.cos() * sinh)
    }

    /// cos(a + bi) = cos a cosh b - i sin a sinh b.
    fn cos(self) -> Self {
        let (sinh, cosh) = hyperbolic(self.im);

        Self::new(self.re.cos() * cosh, -self.re.sin() * sinh)
    }

    /// sinh z = -i sin(iz).
    fn sinh(self) -> Self {
        let rotated = Self::new(-self.im, self.re).sin();

        Self::new(rotated.im, -rotated.re)
    }

    /// cosh z = cos(iz).
    fn cosh(self) -> Self {
        Self::new(-self.im, self.re).cos()
    }

    /// Polar form: |z|^n (cos n arg z + i sin n arg z).
    fn power(self, exponent: f64) -> Result<Self, FormulaError> {
        if self.is_zero() {
            return if exponent > 0.0 {
                Ok(Self::ZERO)
            } else {
                Err(FormulaError::Num)
            };
        }

        Ok(Self::from_polar(
            self.modulus().powf(exponent),
            self.argument() * exponent,
        ))
    }

    const fn is_finite(self) -> bool {
        self.re.is_finite() && self.im.is_finite()
    }
}

/// sinh x and cosh x from `exp_m1`, which keeps sinh precise near zero and
/// is already in the engine.
fn hyperbolic(argument: f64) -> (f64, f64) {
    let up = argument.exp_m1();
    let down = (-argument).exp_m1();

    ((up - down) / 2.0, (up + down) / 2.0 + 1.0)
}

/// The imaginary unit suffix that the arguments of one call use.
struct Suffix(Option<char>);

struct SuffixedComplex {
    number: Complex,
    suffix: Suffix,
}

impl SuffixedComplex {
    const fn plain(number: Complex) -> Self {
        Self {
            number,
            suffix: Suffix(None),
        }
    }
}

impl Suffix {
    /// Records a suffix. Arguments with different suffixes are `#VALUE!`.
    const fn merge(&mut self, suffix: Option<char>) -> Result<(), FormulaError> {
        match (self.0, suffix) {
            (Some(current), Some(next)) if current != next => Err(FormulaError::Value),
            (None, Some(next)) => {
                self.0 = Some(next);
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn letter(&self) -> char {
        self.0.unwrap_or(DEFAULT_SUFFIX)
    }
}

pub(crate) fn evaluate(function: Function, values: &FuncAccumulator) -> EvalResult {
    calculate(function, values).unwrap_or_else(Value::Error)
}

fn calculate(function: Function, values: &FuncAccumulator) -> Result<Value, FormulaError> {
    match function {
        Function::COMPLEX => complex(values),
        Function::IMSUM | Function::IMPRODUCT => fold(function == Function::IMSUM, values),
        Function::IMSUB | Function::IMDIV => binary(function == Function::IMSUB, values),
        Function::IMPOWER => {
            require_arity(values, 2, 2)?;
            let SuffixedComplex {
                number: base,
                suffix,
            } = argument(values, 0)?;
            let exponent = number_arg(values, 1, None)?;

            complex_result(base.power(exponent)?, &suffix)
        }
        Function::IMABS | Function::IMAGINARY | Function::IMARGUMENT | Function::IMREAL => {
            require_arity(values, 1, 1)?;
            let number = argument(values, 0)?.number;

            real_part(function, number)
        }
        Function::IMCONJUGATE
        | Function::IMCOS
        | Function::IMCOSH
        | Function::IMCOT
        | Function::IMCSC
        | Function::IMCSCH
        | Function::IMEXP
        | Function::IMLN
        | Function::IMLOG10
        | Function::IMLOG2
        | Function::IMSEC
        | Function::IMSECH
        | Function::IMSIN
        | Function::IMSINH
        | Function::IMSQRT
        | Function::IMTAN => {
            require_arity(values, 1, 1)?;
            let SuffixedComplex { number, suffix } = argument(values, 0)?;

            complex_result(unary(function, number)?, &suffix)
        }
    }
}

/// `COMPLEX(real_num, i_num, [suffix])`.
fn complex(values: &FuncAccumulator) -> Result<Value, FormulaError> {
    require_arity(values, 2, 3)?;
    let re = number_arg(values, 0, None)?;
    let im = number_arg(values, 1, None)?;
    let suffix = match text_arg(values, 2, Some(""))?.as_ref() {
        "" | "i" => 'i',
        "j" => 'j',
        _ => return Err(FormulaError::Value),
    };

    complex_result(Complex::new(re, im), &Suffix(Some(suffix)))
}

/// `IMSUM` and `IMPRODUCT`: every argument, including cells of ranges.
/// Empty cells and empty arguments are skipped.
fn fold(is_sum: bool, values: &FuncAccumulator) -> Result<Value, FormulaError> {
    require_arity(values, 1, MAX_FUNCTION_ARGS)?;
    let mut suffix = Suffix(None);
    let mut result = if is_sum { Complex::ZERO } else { Complex::ONE };

    for entry in values.entries() {
        // An argument left empty is skipped; an empty cell is 0.
        if entry.is_empty_argument() {
            continue;
        }

        let SuffixedComplex {
            number,
            suffix: entry_suffix,
        } = parse_value(&entry.value)?;
        suffix.merge(entry_suffix.0)?;
        result = if is_sum {
            result.add(number)
        } else {
            result.multiply(number)
        };
    }

    complex_result(result, &suffix)
}

/// `IMSUB(inumber1, inumber2)` and `IMDIV(inumber1, inumber2)`.
fn binary(is_subtract: bool, values: &FuncAccumulator) -> Result<Value, FormulaError> {
    require_arity(values, 2, 2)?;
    let SuffixedComplex {
        number: left,
        mut suffix,
    } = argument(values, 0)?;
    let SuffixedComplex {
        number: right,
        suffix: right_suffix,
    } = argument(values, 1)?;
    suffix.merge(right_suffix.0)?;

    let result = if is_subtract {
        left.subtract(right)
    } else {
        left.divide(right)?
    };

    complex_result(result, &suffix)
}

/// The functions that return one real number.
fn real_part(function: Function, number: Complex) -> Result<Value, FormulaError> {
    let result = if function == Function::IMABS {
        number.modulus()
    } else if function == Function::IMAGINARY {
        number.im
    } else if function == Function::IMREAL {
        number.re
    } else if number.is_zero() {
        return Err(FormulaError::DivZero);
    } else {
        number.argument()
    };

    Ok(Value::number(result))
}

/// The functions of one complex number that return a complex number.
fn unary(function: Function, number: Complex) -> Result<Complex, FormulaError> {
    Ok(match function {
        Function::IMCONJUGATE => Complex::new(number.re, -number.im),
        Function::IMCOS => number.cos(),
        Function::IMCOSH => number.cosh(),
        Function::IMCOT => number.cos().divide(number.sin())?,
        Function::IMCSC => number.sin().reciprocal()?,
        Function::IMCSCH => number.sinh().reciprocal()?,
        Function::IMEXP => number.exp(),
        Function::IMLN => number.ln()?,
        Function::IMLOG10 => scale(number.ln()?, std::f64::consts::LOG10_E),
        Function::IMLOG2 => scale(number.ln()?, std::f64::consts::LOG2_E),
        Function::IMSEC => number.cos().reciprocal()?,
        Function::IMSECH => number.cosh().reciprocal()?,
        Function::IMSIN => number.sin(),
        Function::IMSINH => number.sinh(),
        Function::IMSQRT => number.power(0.5)?,
        Function::IMTAN => number.sin().divide(number.cos())?,
        Function::COMPLEX
        | Function::IMABS
        | Function::IMAGINARY
        | Function::IMARGUMENT
        | Function::IMDIV
        | Function::IMPOWER
        | Function::IMPRODUCT
        | Function::IMREAL
        | Function::IMSUB
        | Function::IMSUM => return Err(FormulaError::Name),
    })
}

fn scale(number: Complex, factor: f64) -> Complex {
    Complex::new(number.re * factor, number.im * factor)
}

fn argument(values: &FuncAccumulator, index: usize) -> FormulaResult<SuffixedComplex> {
    parse_value(values.arg_value(index).unwrap_or(&Value::Blank))
}

fn parse_value(value: &Value) -> FormulaResult<SuffixedComplex> {
    match value {
        Value::Number(number) => Ok(SuffixedComplex::plain(Complex::new(*number, 0.0))),
        Value::Text(text) => parse(text),
        Value::Blank => Ok(SuffixedComplex::plain(Complex::ZERO)),
        Value::Bool(_) => Err(FormulaError::Value),
        Value::Error(error) => Err(*error),
    }
}

/// Reads `a`, `bi`, `a+bi` or `a-bi`, with `i` or `j`. A coefficient of 1
/// may be left out: `i`, `-j`, `3+i`. Text without `i` or `j` is read as any
/// other text that stands for a number, so `"50%"` is 0.5 and `"12:30"` a
/// time. Text that is neither, empty text too, is `#NUM!`.
fn parse(text: &str) -> FormulaResult<SuffixedComplex> {
    let Some(body) = text.strip_suffix(['i', 'j']) else {
        let Ok(real) = number_from_text(text) else {
            return Err(FormulaError::Num);
        };
        return Ok(SuffixedComplex::plain(Complex::new(real, 0.0)));
    };
    let suffix = text.chars().next_back();

    // The imaginary part starts at the last sign that is not the first
    // character and not part of an exponent.
    let split = body
        .char_indices()
        .filter(|&(index, character)| {
            index > 0
                && matches!(character, '+' | '-')
                && !matches!(body.as_bytes()[index - 1], b'e' | b'E')
        })
        .map(|(index, _)| index)
        .next_back();

    let (re, im) = match split {
        Some(index) => (
            parse_real(&body[..index])?,
            parse_coefficient(&body[index..])?,
        ),
        None => (0.0, parse_coefficient(body)?),
    };

    Ok(SuffixedComplex {
        number: Complex::new(re, im),
        suffix: Suffix(suffix),
    })
}

/// An imaginary coefficient; a bare sign or nothing means 1.
fn parse_coefficient(text: &str) -> Result<f64, FormulaError> {
    match text {
        "" | "+" => Ok(1.0),
        "-" => Ok(-1.0),
        _ => parse_real(text),
    }
}

/// A plain decimal number with an optional sign and exponent.
fn parse_real(text: &str) -> Result<f64, FormulaError> {
    let is_plain = !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b'+' | b'-' | b'e' | b'E'));

    if !is_plain {
        return Err(FormulaError::Num);
    }

    text.parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
        .ok_or(FormulaError::Num)
}

fn complex_result(number: Complex, suffix: &Suffix) -> Result<Value, FormulaError> {
    if !number.is_finite() {
        return Err(FormulaError::Num);
    }

    Ok(Value::text(format_complex(number, suffix.letter())))
}

/// Writes `a+bi`, leaving out a zero part and a coefficient of 1.
fn format_complex(number: Complex, suffix: char) -> String {
    let real = general_text(number.re);
    let imaginary = general_text(number.im);

    if number.im == 0.0 {
        return real;
    }

    let coefficient = match imaginary.as_str() {
        "1" => String::new(),
        "-1" => "-".to_owned(),
        _ => imaginary,
    };

    if number.re == 0.0 {
        return format!("{coefficient}{suffix}");
    }

    let sign = if number.im > 0.0 { "+" } else { "" };

    format!("{real}{sign}{coefficient}{suffix}")
}
