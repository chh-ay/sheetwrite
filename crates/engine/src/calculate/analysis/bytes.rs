//! Byte, width and Thai text functions.
//!
//! As in Excel without a double-byte editing language, a character is one
//! byte, and ASC and DBCS return their text unchanged.

mod baht;

use super::super::functions::{apply_func, require_arity, text_arg, FuncAccumulator};
use crate::formula::Func;
use crate::value::types::EvalResult;
use crate::value::types::Value;

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    ASC,
    BAHTTEXT,
    DBCS,
    FINDB,
    LEFTB,
    LENB,
    MIDB,
    REPLACEB,
    RIGHTB,
    SEARCHB,
}

pub(crate) fn evaluate(function: Function, values: &FuncAccumulator) -> EvalResult {
    let character_function = match function {
        Function::LENB => Func::Len,
        Function::LEFTB => Func::Left,
        Function::RIGHTB => Func::Right,
        Function::MIDB => Func::Mid,
        Function::REPLACEB => Func::Replace,
        Function::FINDB => Func::Find,
        Function::SEARCHB => Func::Search,
        Function::ASC | Function::DBCS => return unchanged_text(values),
        Function::BAHTTEXT => return baht::baht_text(values),
    };

    apply_func(character_function, values)
}

fn unchanged_text(values: &FuncAccumulator) -> EvalResult {
    require_arity(values, 1, 1)
        .and_then(|_| text_arg(values, 0, None))
        .map_or_else(Value::Error, Value::text)
}
