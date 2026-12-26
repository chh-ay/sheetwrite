//! Calls a worksheet function with finished values. A measure uses it: it has no cell, so nothing
//! here can read one.

use super::argument::{ArgumentList as _, ValueSource};
use super::functions::{apply_func, module_of, refuses_logical_value, FuncAccumulator};
use super::info::is_of_kind;
use super::not_loaded::Calculation;
use super::read_size::ReadSize;
use crate::calc::Func;
use crate::families::is_resident;
use crate::types::{FormulaError, FormulaResult, Value};

/// Only for functions that [`apply_func`] or [`is_of_kind`] calculates. Every other one gives
/// `#VALUE!`.
pub(crate) fn call_with_values(func: Func, arguments: Vec<Value>) -> Value {
    if let Some(answer) = is_of_kind(func, arguments.first().unwrap_or(&Value::Blank)) {
        return if arguments.len() == 1 {
            Value::Bool(answer)
        } else {
            Value::Error(FormulaError::Value)
        };
    }

    if module_of(func).is_some_and(|module| !is_resident(module)) {
        return Value::Error(FormulaError::Loading);
    }

    let calculation = Calculation::start();
    let mut values = FuncAccumulator::for_func(func, ReadSize::Stored);
    let result = match collect(func, arguments, &mut values) {
        Ok(()) => apply_func(func, &values),
        Err(error) => Value::Error(error),
    };
    values.finish_call();

    if calculation.waits() {
        return Value::Error(FormulaError::Loading);
    }

    result
}

/// An error in any argument comes before a refused logical value, as in a cell.
fn collect(func: Func, arguments: Vec<Value>, values: &mut FuncAccumulator) -> FormulaResult<()> {
    let mut refuses_argument = false;

    for (index, value) in arguments.into_iter().enumerate() {
        refuses_argument |= matches!(value, Value::Bool(_)) && refuses_logical_value(func, index);
        values.push_value(value, ValueSource::Typed)?;
        values.finish_arg_with_missing(1, 1, false)?;
    }

    if refuses_argument {
        return Err(FormulaError::Value);
    }

    Ok(())
}
