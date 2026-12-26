//! A name in `WORKSHEET_FUNCTIONS` whose function `call_with_values` can't calculate would show
//! `#VALUE!` in every measure and look like an error of the measure.

use super::bind::WORKSHEET_FUNCTIONS;
use crate::calc::lookup_func;
use crate::eval::call_with_values;
use crate::types::Value;

const LEAP_DAY: f64 = 45_351.0;
const LEAP_DAY_A_YEAR_LATER: f64 = 45_716.0;
const QUARTER_TO_SEVEN_PM: f64 = 0.781_25;
const HALF_A_MINUTE_PAST_NOON: f64 = 43_230.0 / 86_400.0;

fn number(value: f64) -> Value {
    Value::Number(value)
}

fn text(value: &str) -> Value {
    Value::text(value)
}

fn example(name: &str) -> (Vec<Value>, Value) {
    match name {
        "ABS" => (vec![number(-2.0)], number(2.0)),
        "ACOS" | "LN" => (vec![number(1.0)], number(0.0)),
        "ASIN" | "ATAN" | "SIN" | "TAN" => (vec![number(0.0)], number(0.0)),
        "CONCATENATE" => (vec![text("a"), text("b")], text("ab")),
        "COS" | "EXP" => (vec![number(0.0)], number(1.0)),
        "DATE" => (
            vec![number(2024.0), number(2.0), number(29.0)],
            number(LEAP_DAY),
        ),
        "DATEVALUE" => (vec![text("2024-02-29")], number(LEAP_DAY)),
        "DAY" => (vec![number(LEAP_DAY)], number(29.0)),
        "EDATE" => (
            vec![number(LEAP_DAY), number(12.0)],
            number(LEAP_DAY_A_YEAR_LATER),
        ),
        "EOMONTH" => (vec![number(LEAP_DAY), number(0.0)], number(LEAP_DAY)),
        "EXACT" => (vec![text("a"), text("A")], Value::Bool(false)),
        "FIND" => (vec![text("c"), text("abc")], number(3.0)),
        "HOUR" => (vec![number(QUARTER_TO_SEVEN_PM)], number(18.0)),
        "INT" => (vec![number(-2.5)], number(-3.0)),
        "ISLOGICAL" | "ISTEXT" => (vec![number(1.0)], Value::Bool(false)),
        "ISNONTEXT" | "ISNUMBER" => (vec![number(1.0)], Value::Bool(true)),
        "LEFT" => (vec![text("abc")], text("a")),
        "LEN" => (vec![text("abc")], number(3.0)),
        "LOG" => (vec![number(100.0)], number(2.0)),
        "LOG10" => (vec![number(1000.0)], number(3.0)),
        "LOWER" => (vec![text("AbC")], text("abc")),
        "MID" => (vec![text("abc"), number(2.0), number(1.0)], text("b")),
        "MINUTE" => (vec![number(QUARTER_TO_SEVEN_PM)], number(45.0)),
        "MOD" => (vec![number(-3.0), number(2.0)], number(1.0)),
        "MONTH" => (vec![number(LEAP_DAY)], number(2.0)),
        "POWER" => (vec![number(2.0), number(3.0)], number(8.0)),
        "REPT" => (vec![text("ab"), number(2.0)], text("abab")),
        "RIGHT" => (vec![text("abc"), number(2.0)], text("bc")),
        "ROUND" => (vec![number(2.5), number(0.0)], number(3.0)),
        "ROUNDDOWN" => (vec![number(2.7), number(0.0)], number(2.0)),
        "ROUNDUP" => (vec![number(2.1), number(0.0)], number(3.0)),
        "SEARCH" => (vec![text("C"), text("abc")], number(3.0)),
        "SECOND" => (vec![number(HALF_A_MINUTE_PAST_NOON)], number(30.0)),
        "SIGN" => (vec![number(-2.0)], number(-1.0)),
        "SQRT" => (vec![number(9.0)], number(3.0)),
        "SUBSTITUTE" => (vec![text("aba"), text("a"), text("c")], text("cbc")),
        "TRIM" => (vec![text(" a  b ")], text("a b")),
        "TRUNC" => (vec![number(-2.5)], number(-2.0)),
        "UPPER" => (vec![text("abc")], text("ABC")),
        "YEAR" => (vec![number(LEAP_DAY)], number(2024.0)),
        missing => panic!("{missing} is a worksheet function in DAX: add an example for it"),
    }
}

#[test]
fn every_worksheet_function_in_dax_gives_a_result() {
    for name in WORKSHEET_FUNCTIONS {
        let (arguments, expected) = example(name);
        let function = lookup_func(name).expect("DAX lists only functions of the worksheet");
        assert_eq!(call_with_values(function, arguments), expected, "{name}");
    }
}
