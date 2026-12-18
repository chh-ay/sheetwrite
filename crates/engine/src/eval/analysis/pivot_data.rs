//! `GETPIVOTDATA(data_field, pivot_table, [field1, item1, ...])`: a value
//! cell of a pivot table, named by its data field and row and column items.

use std::borrow::Cow;

use crate::calc::{Ast, Func};
use crate::sheet_handle::SheetHandle;
use crate::store::names::{NameFacts, NameScope};
use crate::store::CellStore;
use crate::types::{FormulaError, Value};

use super::super::lift::ValueArgs;
use super::super::matrix::range_from_ast;
use super::super::value::text_from_value;
use super::super::{EvalAt, EvalPass, EvalResult};

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    GETPIVOTDATA,
}

/// Whether `ast` calls GETPIVOTDATA anywhere, through the defined names it
/// reads too.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Ast has variants that exist only with the analysis feature, so a full list differs between builds; every other node is checked through its children"
)]
pub(crate) fn ast_calls_pivot_data(ast: &Ast, names: NameScope<'_>) -> bool {
    match ast {
        Ast::Func(Func::Analysis(super::GETPIVOTDATA_ID), ..) => true,
        Ast::DefinedName(id, _) => names.facts(*id).has(NameFacts::CALLS_PIVOT_DATA),
        _ => ast.any_child(&mut |child| ast_calls_pivot_data(child, names)),
    }
}

/// The data field and the pivot reference come before the pairs.
const FIXED_ARGUMENTS: usize = 2;
/// Excel takes at most 126 field and item pairs.
const MAX_PAIRS: usize = 126;
/// Every argument but the pivot reference takes one value, so an array or a
/// range of data fields, fields or items gives one value for each element:
/// `GETPIVOTDATA("Sales",A3,"Region",{"East","West"})` returns both regions'
/// sales side by side (verified in Excel 16.0.20625).
pub(super) const VALUE_ARGS: ValueArgs = ValueArgs::ALL.without(1);

pub(crate) fn evaluate_ast(
    store: &CellStore,
    _: Function,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> EvalResult {
    pivot_data(store, arguments, at.sheet, pass, at.depth).unwrap_or_else(Value::Error)
}

fn pivot_data(
    store: &CellStore,
    arguments: &[Ast],
    sheet: SheetHandle,
    pass: &mut EvalPass<'_>,
    depth: usize,
) -> Result<Value, FormulaError> {
    let pair_arguments = arguments.len().saturating_sub(FIXED_ARGUMENTS);
    if arguments.len() < FIXED_ARGUMENTS
        || !pair_arguments.is_multiple_of(2)
        || pair_arguments.div_euclid(2) > MAX_PAIRS
    {
        return Err(FormulaError::Value);
    }

    let text = |ast: &Ast, pass: &mut EvalPass<'_>| {
        text_from_value(&store.eval_ast(ast, sheet, pass, depth + 1)).map(Cow::into_owned)
    };
    let data_field = text(&arguments[0], pass)?;

    // The pivot is the one whose output holds the reference's first cell. A
    // value that is not a reference names no pivot.
    let pivot_cell = match range_from_ast(&arguments[1], store.name_scope(sheet)) {
        Some(range) => range,
        None => {
            return match store.eval_ast(&arguments[1], sheet, pass, depth + 1) {
                Value::Error(error) => Err(error),
                Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank => {
                    Err(FormulaError::Ref)
                }
            }
        }
    };

    let mut items = Vec::with_capacity(pair_arguments.div_euclid(2));
    let (pairs, _) = arguments[FIXED_ARGUMENTS..].as_chunks::<2>();
    for [field_ast, item_ast] in pairs {
        let field = text(field_ast, pass)?;
        // An error, a union included, names no item (verified in Excel 16.0.20625).
        let item = match store.eval_ast(item_ast, sheet, pass, depth + 1) {
            Value::Error(_) => return Err(FormulaError::Ref),
            item @ (Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank) => item,
        };
        items.push((field, item));
    }

    store.pivot_data(
        pivot_cell.sheet,
        (pivot_cell.row_start, pivot_cell.col_start),
        &data_field,
        &items,
    )
}
