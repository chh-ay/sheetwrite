//! Cells hold no furigana, and Excel without it returns `#N/A` for every reference; a 3-D reference
//! is `#VALUE!`. Excel refuses an argument that is not a reference when the formula is entered.

use crate::calc::Ast;
use crate::store::CellStore;
use crate::types::{EvalResult, FormulaError, Value};

use super::super::{EvalAt, EvalPass, LiftedArgs};

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    PHONETIC,
}

pub(super) const fn lifted_args(function: Function) -> LiftedArgs {
    match function {
        Function::PHONETIC => LiftedArgs::NONE,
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
