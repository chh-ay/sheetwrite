//! Cells hold no furigana, and Excel without it returns `#N/A` for every reference; a 3-D reference
//! is `#VALUE!`. Excel refuses an argument that is not a reference when the formula is entered.

use crate::formula::Ast;
use crate::store::CellStore;
use crate::value::types::EvalResult;
use crate::value::types::FormulaError;
use crate::value::types::Value;

use super::super::{EvalAt, EvalPass, ValueArgs};

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    PHONETIC,
}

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
