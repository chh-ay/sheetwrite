//! Byte, width and Thai text functions of the full engine: `LENB`, `LEFTB`,
//! `RIGHTB`, `MIDB`, `REPLACEB`, `FINDB`, `SEARCHB`, `ASC`, `DBCS` and
//! `BAHTTEXT`.
//!
//! The byte functions count one byte per character, as Excel does when the
//! default editing language is not a double-byte language, so each one
//! evaluates with its character function. Under such a language ASC and DBCS
//! return their text unchanged (verified in Excel 16.0.20625).

mod baht;

use super::super::functions::{apply_func, require_arity, text_arg, FuncAccumulator};
use crate::calc::Func;
use crate::types::{EvalResult, Value};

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
