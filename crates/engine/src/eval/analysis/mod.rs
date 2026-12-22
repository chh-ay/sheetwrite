//! The function families that load on demand.

// Each hook macro declares its hooks as functions of a module named by its
// first argument, `<family>_<kind>`, so a hook keeps a name that says its
// family in the built module: `eval::analysis::FAMILIES::finance_scalar::evaluate`.
// The `wasm-split` manifest moves the evaluators by those names.

macro_rules! scalar_hook {
    ($hooks:ident: $family:ident::$evaluate:ident) => {{
        mod $hooks {
            use super::*;

            pub(in crate::eval::analysis) fn evaluate(
                func: Func,
                values: &FuncAccumulator,
            ) -> EvalResult {
                $family::$evaluate($family::Function::of(func), values)
            }
        }
        let evaluator: ScalarEvaluator = $hooks::evaluate;
        evaluator
    }};
}

/// An AST hook that passes `family`'s typed function to `evaluate`. The
/// second form passes another type instead of the family's `Function`, such
/// as `lambda::Invocation`; that type needs an `of(id)` as `Function` has.
macro_rules! ast_hook {
    ($hooks:ident: $family:ident::$evaluate:ident) => {
        ast_hook!($hooks: $family::$evaluate, $family::Function)
    };
    ($hooks:ident: $family:ident::$evaluate:ident, $input:ty) => {{
        mod $hooks {
            use super::*;

            pub(in crate::eval::analysis) fn evaluate(
                store: &CellStore,
                func: Func,
                arguments: &[Ast],
                at: EvalAt,
                pass: &mut EvalPass<'_>,
            ) -> EvalResult {
                if stack_low(pass) {
                    return EvalResult::Error(FormulaError::Num);
                }
                $family::$evaluate(store, <$input>::of(func), arguments, at, pass)
            }
        }
        let evaluator: AstEvaluator = $hooks::evaluate;
        evaluator
    }};
}

/// The array hooks of `family`: its `shape`, `bound` and `evaluate`, each given the typed function as `ast_hook!` gives it.
macro_rules! array_hooks {
    ($hooks:ident: $family:ident::$evaluate:ident) => {
        array_hooks!($hooks: $family::$evaluate, $family::Function)
    };
    ($hooks:ident: $family:ident::$evaluate:ident, $input:ty) => {{
        mod $hooks {
            use super::*;

            pub(in crate::eval::analysis) fn shape(
                store: &CellStore,
                func: Func,
                arguments: &[Ast],
                sheet: SheetHandle,
                pass: &mut EvalPass<'_>,
            ) -> FormulaResult<ArrayShape> {
                if stack_low(pass) {
                    return Err(FormulaError::Num);
                }
                $family::shape(store, <$input>::of(func), arguments, sheet, pass)
            }

            pub(in crate::eval::analysis) fn bound(
                store: &CellStore,
                func: Func,
                arguments: &[Ast],
                sheet: SheetHandle,
                pass: &mut EvalPass<'_>,
            ) -> Result<usize, FormulaError> {
                if stack_low(pass) {
                    return Err(FormulaError::Num);
                }
                $family::bound(store, <$input>::of(func), arguments, sheet, pass)
            }

            pub(in crate::eval::analysis) fn evaluate(
                store: &CellStore,
                func: Func,
                arguments: &[Ast],
                at: EvalAt,
                pass: &mut EvalPass<'_>,
            ) -> Result<EvalMatrix, FormulaError> {
                if stack_low(pass) {
                    return Err(FormulaError::Num);
                }
                $family::$evaluate(store, <$input>::of(func), arguments, at, pass)
            }
        }
        ArrayHooks {
            shape: $hooks::shape,
            bound: $hooks::bound,
            evaluate: $hooks::evaluate,
        }
    }};
}

/// Whether a LAMBDA call is in progress and the stack of the code that
/// asks has too little left to go deeper. Inlined, so a family's hook asks
/// about the family's own stack.
#[inline(always)]
pub(in crate::eval) fn stack_low(pass: &EvalPass<'_>) -> bool {
    pass.results
        .call_frame()
        .is_some_and(lambda::CallFrame::stack_low)
}

mod aggregate;
mod bessel;
mod bytes;
mod compatibility;
mod complex;
mod database;
mod dates;
mod depreciation;
mod descriptive;
mod discrete;
mod distributions;
mod engineering;
mod euro;
mod finance;
mod forecast_ets;
mod groupby;
mod hypothesis;
pub(crate) use groupby::grouping;
pub(crate) use pivot_data::ast_calls_pivot_data;
pub(crate) mod lambda;
pub(super) mod math;
mod matrices;
mod phonetic;
mod pivot_data;
mod random_array;
mod regression;
mod reshape;
mod securities;
mod text;
mod units;
mod web;

use crate::calc::{Ast, Family, Func, Gives};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{EvalResult, FormulaError, FormulaResult, Value};

use super::functions::FuncAccumulator;
use super::matrix::EvalMatrix;
use super::shape::ArrayShape;
use super::{EvalAt, EvalPass};

/// The argument coercions families call for every value, inlined into each
/// family so that `wasm-split` leaves no call into the primary module there.
mod arguments {
    pub(super) use super::super::functions::{
        bool_arg_inline as bool_arg, integer_arg_inline as integer_arg,
        number_arg_inline as number_arg,
    };
}

/// A cell of a function that reads numbers only, such as the regression and
/// matrix functions: text, logical values and blanks are `#VALUE!`, as in
/// Excel, and an error stays itself. `#[inline(always)]` for the reason of
/// [`arguments`].
#[inline(always)]
pub(super) const fn strict_number(value: &Value) -> Result<f64, FormulaError> {
    match value {
        Value::Number(number) => Ok(*number),
        Value::Error(error) => Err(*error),
        Value::Text(_) | Value::Bool(_) | Value::Blank => Err(FormulaError::Value),
    }
}

pub(super) type ScalarEvaluator = fn(Func, &FuncAccumulator) -> EvalResult;
pub(super) type AstEvaluator =
    fn(&CellStore, Func, &[Ast], EvalAt, &mut EvalPass<'_>) -> EvalResult;
pub(super) type MatrixEvaluator =
    fn(&CellStore, Func, &[Ast], EvalAt, &mut EvalPass<'_>) -> Result<EvalMatrix, FormulaError>;

/// Shape and bound hooks receive the pass that asks, so work they share with
/// the evaluation that follows, such as compiled regex programs, is done once.
pub(super) type ShapeEvaluator =
    fn(&CellStore, Func, &[Ast], SheetHandle, &mut EvalPass<'_>) -> FormulaResult<ArrayShape>;
pub(super) type BoundEvaluator =
    fn(&CellStore, Func, &[Ast], SheetHandle, &mut EvalPass<'_>) -> Result<usize, FormulaError>;

/// Array hooks must use the same shape, byte and work limits as built-in arrays.
pub(super) struct ArrayHooks {
    pub(super) shape: ShapeEvaluator,
    pub(super) bound: BoundEvaluator,
    pub(super) evaluate: MatrixEvaluator,
}

/// The code of one family; `functions/table.rs` has everything else about it.
pub(super) struct Evaluators {
    family: Family,
    pub(super) evaluate: Option<ScalarEvaluator>,
    /// Runs before accumulator coercion and retains the original arguments.
    pub(super) evaluate_ast: Option<AstEvaluator>,
    pub(super) array: Option<ArrayHooks>,
}

const FAMILIES: [Evaluators; Family::ALL.len()] = [
    Evaluators {
        family: Family::Groupby,
        evaluate: None,
        evaluate_ast: Some(ast_hook!(groupby_ast: groupby::evaluate_ast)),
        array: Some(array_hooks!(groupby_array: groupby::evaluate_matrix)),
    },
    Evaluators {
        family: Family::Aggregate,
        evaluate: None,
        evaluate_ast: Some(ast_hook!(aggregate_ast: aggregate::evaluate_ast)),
        array: None,
    },
    Evaluators {
        family: Family::Database,
        evaluate: None,
        evaluate_ast: Some(ast_hook!(database_ast: database::evaluate_ast)),
        array: None,
    },
    Evaluators {
        family: Family::Dates,
        evaluate: Some(scalar_hook!(dates_scalar: dates::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Evaluators {
        family: Family::Descriptive,
        evaluate: Some(scalar_hook!(descriptive_scalar: descriptive::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Evaluators {
        family: Family::Distributions,
        evaluate: Some(scalar_hook!(distributions_scalar: distributions::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Evaluators {
        family: Family::Compatibility,
        evaluate: Some(scalar_hook!(compatibility_scalar: compatibility::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Evaluators {
        family: Family::Discrete,
        evaluate: Some(scalar_hook!(discrete_scalar: discrete::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Evaluators {
        family: Family::Hypothesis,
        evaluate: Some(scalar_hook!(hypothesis_scalar: hypothesis::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Evaluators {
        family: Family::Engineering,
        evaluate: Some(scalar_hook!(engineering_scalar: engineering::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Evaluators {
        family: Family::Complex,
        evaluate: Some(scalar_hook!(complex_scalar: complex::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Evaluators {
        family: Family::Bessel,
        evaluate: Some(scalar_hook!(bessel_scalar: bessel::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Evaluators {
        family: Family::Units,
        evaluate: Some(scalar_hook!(units_scalar: units::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Evaluators {
        family: Family::Bytes,
        evaluate: Some(scalar_hook!(bytes_scalar: bytes::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Evaluators {
        family: Family::Finance,
        evaluate: Some(scalar_hook!(finance_scalar: finance::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Evaluators {
        family: Family::Euro,
        evaluate: None,
        evaluate_ast: Some(ast_hook!(euro_ast: euro::evaluate_ast)),
        array: None,
    },
    Evaluators {
        family: Family::Depreciation,
        evaluate: Some(scalar_hook!(depreciation_scalar: depreciation::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Evaluators {
        family: Family::Securities,
        evaluate: Some(scalar_hook!(securities_scalar: securities::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Evaluators {
        family: Family::Math,
        evaluate: Some(scalar_hook!(math_scalar: math::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Evaluators {
        family: Family::Matrices,
        evaluate: None,
        evaluate_ast: Some(ast_hook!(matrices_ast: matrices::evaluate_ast)),
        array: Some(array_hooks!(matrices_array: matrices::evaluate_matrix)),
    },
    Evaluators {
        family: Family::RandomArray,
        evaluate: None,
        evaluate_ast: Some(ast_hook!(random_array_ast: random_array::evaluate_ast)),
        array: Some(array_hooks!(random_array_array: random_array::evaluate_matrix)),
    },
    Evaluators {
        family: Family::Regression,
        evaluate: Some(scalar_hook!(regression_scalar: regression::evaluate)),
        evaluate_ast: None,
        array: Some(array_hooks!(regression_array: regression::evaluate_array)),
    },
    Evaluators {
        family: Family::Text,
        evaluate: None,
        evaluate_ast: Some(ast_hook!(text_ast: text::evaluate_ast)),
        array: Some(array_hooks!(text_array: text::evaluate_matrix)),
    },
    Evaluators {
        family: Family::Web,
        evaluate: None,
        evaluate_ast: Some(ast_hook!(web_ast: web::evaluate_ast)),
        array: Some(array_hooks!(web_array: web::evaluate_matrix)),
    },
    Evaluators {
        family: Family::Phonetic,
        evaluate: None,
        evaluate_ast: Some(ast_hook!(phonetic_ast: phonetic::evaluate_ast)),
        array: None,
    },
    Evaluators {
        family: Family::Reshape,
        evaluate: None,
        evaluate_ast: None,
        array: Some(array_hooks!(reshape_array: reshape::evaluate)),
    },
    Evaluators {
        family: Family::PivotData,
        evaluate: None,
        evaluate_ast: Some(ast_hook!(pivot_data_ast: pivot_data::evaluate_ast)),
        array: None,
    },
    Evaluators {
        family: Family::Lambda,
        evaluate: None,
        evaluate_ast: Some(ast_hook!(lambda_ast: lambda::evaluate, lambda::Invocation)),
        array: Some(array_hooks!(lambda_array: lambda::evaluate_matrix, lambda::Invocation)),
    },
    Evaluators {
        family: Family::ForecastEts,
        evaluate: Some(scalar_hook!(forecast_ets_scalar: forecast_ets::evaluate)),
        evaluate_ast: None,
        array: None,
    },
];

const _: () = {
    let mut at = 0;
    while at < FAMILIES.len() {
        assert!(
            FAMILIES[at].family.index() == Family::ALL[at].index(),
            "FAMILIES follows the order of functions/table.rs"
        );
        at += 1;
    }
};

pub(super) const fn evaluators(family: Family) -> &'static Evaluators {
    &FAMILIES[family.index()]
}

/// Every call into a family's evaluators asks first: until the loader
/// instantiates the family's module, they are placeholders.
#[inline]
pub(crate) fn resident(family: Family) -> bool {
    crate::families::is_resident(family.module())
}

/// The array hooks of `func`'s family when the call gives an array without
/// running once for each element of an argument.
pub(super) fn array_hooks(
    func: Func,
    arguments: &[Ast],
    shapes: super::array::Shapes<'_>,
) -> Option<&'static ArrayHooks> {
    let gives_array = match func.behaviour().gives {
        Gives::Array => true,
        Gives::LambdaResult => lambda::reduce_produces_array(arguments, shapes),
        Gives::OneValue
        | Gives::WhatArgumentsGive
        | Gives::Selection
        | Gives::OneForEachCell
        | Gives::RangeAtRun => false,
    };

    evaluators(func.family()?)
        .array
        .as_ref()
        .filter(|_| gives_array)
}

pub(super) fn evaluate_scalar(func: Func, values: &FuncAccumulator) -> EvalResult {
    let Some(family) = func.family() else {
        return Value::Error(FormulaError::Value);
    };

    evaluators(family)
        .evaluate
        .map_or(Value::Error(FormulaError::Name), |evaluate| {
            evaluate(func, values)
        })
}

/// Returns the positions `0..count` in stable sorted order.
///
/// Family position sorts go through the engine's shared stable index sort,
/// [`crate::sorting::sort_indices_by`], so they add no sort of their own.
/// A plain sort of numbers can use [`crate::sorting::sort_f64`] instead: equal
/// numbers cannot be told apart, so their order does not matter.
pub(super) fn sorted_positions(
    count: usize,
    compare: &mut dyn FnMut(usize, usize) -> std::cmp::Ordering,
) -> Vec<usize> {
    let mut positions: Vec<u32> = (0..count as u32).collect();
    crate::sorting::sort_indices_by(&mut positions, &mut |left, right| {
        compare(left as usize, right as usize)
    });
    positions
        .into_iter()
        .map(|position| position as usize)
        .collect()
}

/// How many of `first`, `first + 1`, `first + 2`, … are at most `last`: the
/// trip count of a loop over whole-numbered periods or counts held as
/// doubles. Counting with an integer keeps such a loop finite where adding 1
/// to a double past 2^53 would no longer move it; NaN gives no steps.
pub(super) fn whole_steps(first: f64, last: f64) -> u64 {
    if last >= first {
        ((last - first) as u64).saturating_add(1)
    } else {
        0
    }
}
