//! PHONETIC, which reads the furigana Japanese editions of Excel store with
//! a cell's text. Cells hold no furigana, and Excel without it returns
//! `#N/A` for every reference, whatever the cells hold; a 3-D reference is
//! `#VALUE!`. Excel refuses an argument that is not a reference when the
//! formula is entered.

use crate::calc::Ast;
use crate::store::CellStore;
use crate::types::{EvalResult, FormulaError, Value};

use super::super::{EvalAt, EvalPass, ValueArgs};

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    PHONETIC,
}

/// The argument is a reference.
pub(super) const fn value_args(function: Function) -> ValueArgs {
    match function {
        Function::PHONETIC => ValueArgs::NONE,
    }
}

pub(crate) const fn evaluate_ast(
    _: &CellStore,
    _: Function,
    arguments: &[Ast],
    _: EvalAt,
    _: &mut EvalPass<'_>,
) -> EvalResult {
    match arguments {
        [Ast::SheetSpan(_)] => Value::Error(FormulaError::Value),
        _ => Value::Error(FormulaError::Na),
    }
}
