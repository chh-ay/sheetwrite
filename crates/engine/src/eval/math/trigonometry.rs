//! Trigonometric, hyperbolic and angle functions. Angles are in radians.

use crate::calc::Func;
use crate::types::{EvalResult, FormulaError, FormulaResult, Value};

use super::super::functions::{number_arg, require_arity, FuncAccumulator};

/// COT, CSC, SEC, COTH, CSCH and SECH need an absolute value below 2^27,
/// as their Microsoft Support pages say; SIN, COS and TAN do too in Excel 16,
/// which answers `#NUM!` from `SIN(134217728)` on.
const ANGLE_LIMIT: f64 = 134_217_728.0;

pub(in crate::eval) fn apply(func: Func, values: &FuncAccumulator) -> EvalResult {
    let result = if func == Func::Atan2 {
        point_angle(values)
    } else {
        require_arity(values, 1, 1)
            .and_then(|_| number_arg(values, 0, None))
            .and_then(|number| unary(func, number))
    };

    match result {
        Ok(number) if number.is_finite() => Value::number(number),
        Ok(_) => Value::Error(FormulaError::Num),
        Err(error) => Value::Error(error),
    }
}

/// See `Func::Atanh` in `unary`.
const ATANH_LINEAR_LIMIT: f64 = 1.490_116_119_384_765_6e-8;

const fn ensure(is_valid: bool) -> Result<(), FormulaError> {
    if is_valid {
        Ok(())
    } else {
        Err(FormulaError::Num)
    }
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the last function of the group takes the fallback arm; listing the 200 other Func variants adds nothing"
)]
fn unary(func: Func, number: f64) -> FormulaResult<f64> {
    match func {
        Func::Sin | Func::Cos | Func::Tan => {
            ensure(number.abs() < ANGLE_LIMIT)?;

            Ok(match func {
                Func::Sin => number.sin(),
                Func::Cos => number.cos(),
                _ => number.tan(),
            })
        }
        Func::Asin => {
            ensure((-1.0..=1.0).contains(&number))?;

            Ok(number.asin())
        }
        // Excel's arccosine near ±1 is pi/2 - ASIN(x), as its results there
        // show: ACOS(0.99999999999) is 4.472136139854754E-06, 190,000 units in
        // the last place from the correctly rounded 4.472136140016396E-06.
        Func::Acos => {
            ensure((-1.0..=1.0).contains(&number))?;

            Ok(if number.abs() > 0.5 {
                std::f64::consts::FRAC_PI_2 - number.asin()
            } else {
                number.acos()
            })
        }
        Func::Atan => Ok(number.atan()),
        // The arccotangent is between 0 and pi.
        Func::Acot => Ok(std::f64::consts::FRAC_PI_2 - number.atan()),
        // Excel's hyperbolic functions are their textbook formulas, so they
        // overflow where those do: SINH(710) and ASINH(1E155) are #NUM! in
        // Excel 16, and ASINH(1E-8) carries the rounding of ln(1 + 1E-8).
        Func::Sinh => {
            ensure(number.abs().exp().is_finite())?;

            Ok(number.sinh())
        }
        Func::Cosh => Ok((number.exp() + (-number).exp()) / 2.0),
        Func::Tanh => Ok(number.tanh()),
        Func::Asinh => {
            let magnitude = (number.abs() + (number * number + 1.0).sqrt()).ln();
            // Adding 0 turns the -0 of a tiny negative number into Excel's 0.
            Ok(magnitude.copysign(number) + 0.0)
        }
        Func::Acosh => {
            ensure(number >= 1.0)?;

            Ok((number + (number * number - 1.0).sqrt()).ln())
        }
        Func::Atanh => {
            ensure(number.abs() < 1.0)?;

            // Below 2^-26 the x^3/3 term is under half a unit in the last
            // place, and Excel answers x itself (ATANH(1E-10) is 1E-10).
            Ok(if number.abs() < ATANH_LINEAR_LIMIT {
                number
            } else {
                ((1.0 + number) / (1.0 - number)).ln() / 2.0
            })
        }
        Func::Acoth => {
            ensure(number.abs() > 1.0)?;

            // ln((x + 1) / (x - 1)) / 2, written with ln_1p for precision
            // when x is large.
            Ok((2.0 / (number - 1.0)).ln_1p() / 2.0)
        }
        Func::Degrees => Ok(number.to_degrees()),
        Func::Radians => Ok(number.to_radians()),
        _ => reciprocal(func, number),
    }
}

/// COT, CSC, SEC, COTH, CSCH and SECH: one over TAN, SIN, COS, TANH, SINH
/// and COSH. A zero denominator is `#DIV/0!`.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the last function of the group takes the fallback arm; listing the 200 other Func variants adds nothing"
)]
fn reciprocal(func: Func, number: f64) -> FormulaResult<f64> {
    ensure(number.abs() < ANGLE_LIMIT)?;

    let denominator = match func {
        Func::Cot => number.tan(),
        Func::Csc => number.sin(),
        Func::Sec => number.cos(),
        Func::Coth => number.tanh(),
        Func::Csch => number.sinh(),
        _ => number.cosh(),
    };

    if denominator == 0.0 {
        return Err(FormulaError::DivZero);
    }

    Ok(1.0 / denominator)
}

/// `ATAN2(x_num, y_num)`: the angle of the point (x, y), from -pi to pi. The
/// origin is `#DIV/0!`.
fn point_angle(values: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(values, 2, 2)?;

    let x_coordinate = number_arg(values, 0, None)?;
    let y_coordinate = number_arg(values, 1, None)?;

    if x_coordinate == 0.0 && y_coordinate == 0.0 {
        return Err(FormulaError::DivZero);
    }

    Ok(y_coordinate.atan2(x_coordinate))
}
