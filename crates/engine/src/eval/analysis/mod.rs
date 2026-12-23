//! The function families that load on demand.

/// Declares a family's functions once: the `NAMES` the registry looks names
/// up in, and the `Function` enum the family's evaluators match. List the
/// functions in ASCII order of their names, because `lookup` binary-searches
/// `NAMES`. A name defaults to its variant's spelling; a name with dots
/// gives it after `=`. A function's registry index is its position in both
/// lists, so an id always names the same variant.
macro_rules! family_functions {
    ($(#[$attribute:meta])* $($function:ident $(= $name:literal)?,)+) => {
        pub(crate) const NAMES: &[&str] = &[
            $(family_functions!(@name $function $(= $name)?)),+
        ];

        /// The functions of this family, in the order of [`NAMES`].
        $(#[$attribute])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub(crate) enum Function {
            $($function),+
        }

        impl Function {
            const ALL: &'static [Self] = &[$(Self::$function),+];

            /// The function a registry id of this family names. Every such
            /// id indexes this family's `NAMES`, so it indexes `ALL` too.
            pub(crate) fn of(id: u16) -> Self {
                Self::ALL[usize::from(id & super::NAME_MASK)]
            }

            /// The registered name: `NAMES` at this function's index.
            pub(crate) const fn name(self) -> &'static str {
                NAMES[self as usize]
            }
        }

        impl std::fmt::Display for Function {
            fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                out.write_str(self.name())
            }
        }
    };
    (@name $function:ident = $name:literal) => {
        $name
    };
    (@name $function:ident) => {
        stringify!($function)
    };
}

// Each hook macro declares its hooks as functions of a module named by its
// first argument, `<family>_<kind>`, so a hook keeps a name that says its
// family in the built module: `eval::analysis::FAMILIES::finance_scalar::evaluate`.
// The `wasm-split` manifest moves the evaluators by those names; the
// `produces_array` hooks answer shape questions before a family is resident,
// so they stay closures in the primary.

macro_rules! scalar_hook {
    ($hooks:ident: $family:ident::$evaluate:ident) => {{
        mod $hooks {
            use super::*;

            pub(in crate::eval::analysis) fn evaluate(
                id: u16,
                values: &FuncAccumulator,
            ) -> EvalResult {
                $family::$evaluate($family::Function::of(id), values)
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
                id: u16,
                arguments: &[Ast],
                at: EvalAt,
                pass: &mut EvalPass<'_>,
            ) -> EvalResult {
                if stack_low(pass) {
                    return EvalResult::Error(FormulaError::Num);
                }
                $family::$evaluate(store, <$input>::of(id), arguments, at, pass)
            }
        }
        let evaluator: AstEvaluator = $hooks::evaluate;
        evaluator
    }};
}

/// The array hooks of `family`: `sized by` its size bound, or `unsized` when
/// only the evaluation tells the size of its arrays.
macro_rules! array_hooks {
    ($hooks:ident: $family:ident::$evaluate:ident, unsized) => {
        array_hooks!(
            $hooks: $family::$evaluate, $family::Function,
            |_, _, _, _| SizeBound::UNKNOWN
        )
    };
    ($hooks:ident: $family:ident::$evaluate:ident, sized by $bound:ident) => {
        array_hooks!(
            $hooks: $family::$evaluate, $family::Function,
            |store, id, arguments, sheet| {
                $family::$bound(store, $family::Function::of(id), arguments, sheet)
            }
        )
    };
    ($hooks:ident: $family:ident::$evaluate:ident, $input:ty, $bound:expr) => {{
        mod $hooks {
            use super::*;

            pub(in crate::eval::analysis) fn evaluate(
                store: &CellStore,
                id: u16,
                arguments: &[Ast],
                at: EvalAt,
                pass: &mut EvalPass<'_>,
            ) -> Result<EvalMatrix, FormulaError> {
                if stack_low(pass) {
                    return Err(FormulaError::Num);
                }
                $family::$evaluate(store, <$input>::of(id), arguments, at, pass)
            }
        }
        ArrayHooks {
            produces_array: |id, arguments, shapes| {
                $family::produces_array(<$input>::of(id), arguments, shapes)
            },
            size_bound: $bound,
            evaluate: $hooks::evaluate,
        }
    }};
}

/// Whether the stack of the code that asks has too little left to go deeper.
/// A family's stack is small enough for names that use one another to fill
/// it; the primary module's only fills in a LAMBDA call. Inlined, so a
/// family's hook asks about the family's own stack.
#[inline(always)]
pub(in crate::eval) fn stack_low(pass: &EvalPass<'_>) -> bool {
    let family_low = crate::stack::family_low();
    let calls = pass.results.call_frame();
    calls.is_some_and(|frame| frame.stack_low(family_low)) || family_low
}

/// [`stack_low`] while a LAMBDA call is in progress, else `false`.
#[inline(always)]
pub(in crate::eval) fn call_stack_low(pass: &EvalPass<'_>) -> bool {
    pass.results
        .call_frame()
        .is_some_and(|frame| frame.stack_low(false))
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
pub(super) use text::lookup_pattern_end_family;
pub(super) use text::lookup_pattern_family;
pub(super) use text::lookup_pattern_matches_family;
pub(super) use text::LookupPattern;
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

use crate::calc::{profile_of, Ast};
use crate::families::Module;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{EvalResult, FormulaError, Value};

use super::functions::FuncAccumulator;
use super::lift::ValueArgs;
use super::matrix::EvalMatrix;
use super::read_size::Pairing;
use super::shape::SizeBound;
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

pub(super) type ScalarEvaluator = fn(u16, &FuncAccumulator) -> EvalResult;
pub(super) type AstEvaluator = fn(&CellStore, u16, &[Ast], EvalAt, &mut EvalPass<'_>) -> EvalResult;
pub(super) type MatrixEvaluator =
    fn(&CellStore, u16, &[Ast], EvalAt, &mut EvalPass<'_>) -> Result<EvalMatrix, FormulaError>;

pub(super) type BoundRule = fn(&CellStore, u16, &[Ast], SheetHandle) -> SizeBound;

pub(super) type ArrayTest = fn(u16, &[Ast], super::array::Shapes<'_>) -> bool;

/// Array hooks must use the same shape, byte and work limits as built-in arrays.
pub(super) struct ArrayHooks {
    pub(super) produces_array: ArrayTest,
    size_bound: BoundRule,
    pub(super) evaluate: MatrixEvaluator,
}

pub(super) struct Family {
    /// ASCII uppercase spellings in ASCII order, so that `lookup` can binary-search them.
    pub(super) names: &'static [&'static str],
    /// The module `wasm-split` moves the family's evaluators into.
    pub(super) module: Module,
    /// Whether a function's single-cell arguments are references, like
    /// `SUM(A1)`: text and logical values in the cell are ignored instead of
    /// converted.
    pub(super) reference_cells: fn(u16) -> bool,
    /// The arguments of a function that take one value, so that an array
    /// there runs the function once for each element (`eval/lift.rs`).
    pub(super) value_args: fn(u16) -> ValueArgs,
    pub(super) evaluate: Option<ScalarEvaluator>,
    /// Runs before accumulator coercion and retains the original arguments.
    pub(super) evaluate_ast: Option<AstEvaluator>,
    pub(super) array: Option<ArrayHooks>,
}

/// A family where no function reads single-cell arguments as references.
const NO_REFERENCE_CELLS: fn(u16) -> bool = |_| false;
/// A family whose functions take one value in every argument.
const EVERY_ARGUMENT: fn(u16) -> ValueArgs = |_| ValueArgs::ALL;
/// A family of Analysis ToolPak functions that take one value in every
/// argument and refuse a range there (`eval/lift.rs`).
const EVERY_TOOLPAK_ARGUMENT: fn(u16) -> ValueArgs = |_| ValueArgs::ALL.of_tool_pak();

/// The arguments of a LAMBDA-family function that take one value:
/// MAKEARRAY's row and column counts and REDUCE's initial value. A range
/// there runs the call once for each cell, and each element keeps the
/// top-left value of its own result (verified in Excel 16.0.20625). The
/// other arguments are arrays and LAMBDAs.
const fn lambda_value_args(function: lambda::Function) -> ValueArgs {
    use lambda::Function;
    match function {
        Function::MAKEARRAY => ValueArgs::at(&[0, 1]),
        Function::REDUCE => ValueArgs::at(&[0]),
        Function::BYCOL
        | Function::BYROW
        | Function::ISOMITTED
        | Function::LAMBDA
        | Function::MAP
        | Function::SCAN => ValueArgs::NONE,
    }
}

const FAMILIES: &[Family] = &[
    Family {
        names: groupby::NAMES,
        module: Module::Array,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: |id| groupby::value_args(groupby::Function::of(id)),
        evaluate: None,
        evaluate_ast: Some(ast_hook!(groupby_ast: groupby::evaluate_ast)),
        array: Some(array_hooks!(groupby_array: groupby::evaluate_matrix, unsized)),
    },
    Family {
        names: aggregate::NAMES,
        module: Module::Math,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: |_| ValueArgs::at(&[0, 1]),
        evaluate: None,
        evaluate_ast: Some(ast_hook!(aggregate_ast: aggregate::evaluate_ast)),
        array: None,
    },
    Family {
        names: database::NAMES,
        module: Module::Database,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: |_| database::VALUE_ARGS,
        evaluate: None,
        evaluate_ast: Some(ast_hook!(database_ast: database::evaluate_ast)),
        array: None,
    },
    Family {
        names: dates::NAMES,
        module: Module::Dates,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: |id| dates::value_args(dates::Function::of(id)),
        evaluate: Some(scalar_hook!(dates_scalar: dates::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Family {
        names: descriptive::NAMES,
        module: Module::Stats,
        reference_cells: |id| descriptive::reads_cells_as_references(descriptive::Function::of(id)),
        value_args: |id| descriptive::value_args(descriptive::Function::of(id)),
        evaluate: Some(scalar_hook!(descriptive_scalar: descriptive::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Family {
        names: distributions::NAMES,
        module: Module::Stats,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: EVERY_ARGUMENT,
        evaluate: Some(scalar_hook!(distributions_scalar: distributions::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Family {
        names: compatibility::NAMES,
        module: Module::Stats,
        reference_cells: |id| {
            compatibility::reads_cells_as_references(compatibility::Function::of(id))
        },
        value_args: |id| compatibility::value_args(compatibility::Function::of(id)),
        evaluate: Some(scalar_hook!(compatibility_scalar: compatibility::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Family {
        names: discrete::NAMES,
        module: Module::Stats,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: EVERY_ARGUMENT,
        evaluate: Some(scalar_hook!(discrete_scalar: discrete::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Family {
        names: hypothesis::NAMES,
        module: Module::Stats,
        reference_cells: |id| hypothesis::reads_cells_as_references(hypothesis::Function::of(id)),
        value_args: |id| hypothesis::value_args(hypothesis::Function::of(id)),
        evaluate: Some(scalar_hook!(hypothesis_scalar: hypothesis::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Family {
        names: engineering::NAMES,
        module: Module::Engineering,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: |id| engineering::value_args(engineering::Function::of(id)),
        evaluate: Some(scalar_hook!(engineering_scalar: engineering::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Family {
        names: complex::NAMES,
        module: Module::Engineering,
        reference_cells: |id| complex::reads_cells_as_references(complex::Function::of(id)),
        value_args: |id| complex::value_args(complex::Function::of(id)),
        evaluate: Some(scalar_hook!(complex_scalar: complex::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Family {
        names: bessel::NAMES,
        module: Module::Engineering,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: EVERY_TOOLPAK_ARGUMENT,
        evaluate: Some(scalar_hook!(bessel_scalar: bessel::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Family {
        names: units::NAMES,
        module: Module::Engineering,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: EVERY_TOOLPAK_ARGUMENT,
        evaluate: Some(scalar_hook!(units_scalar: units::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Family {
        names: bytes::NAMES,
        module: Module::Text,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: EVERY_ARGUMENT,
        evaluate: Some(scalar_hook!(bytes_scalar: bytes::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Family {
        names: finance::NAMES,
        module: Module::Finance,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: |id| finance::value_args(finance::Function::of(id)),
        evaluate: Some(scalar_hook!(finance_scalar: finance::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Family {
        names: euro::NAMES,
        module: Module::Finance,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: |id| euro::value_args(euro::Function::of(id)),
        evaluate: None,
        evaluate_ast: Some(ast_hook!(euro_ast: euro::evaluate_ast)),
        array: None,
    },
    Family {
        names: depreciation::NAMES,
        module: Module::Finance,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: |id| depreciation::value_args(depreciation::Function::of(id)),
        evaluate: Some(scalar_hook!(depreciation_scalar: depreciation::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Family {
        names: securities::NAMES,
        module: Module::Finance,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: |id| securities::value_args(securities::Function::of(id)),
        evaluate: Some(scalar_hook!(securities_scalar: securities::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Family {
        names: math::NAMES,
        module: Module::Math,
        reference_cells: |id| math::reads_cells_as_references(math::Function::of(id)),
        value_args: |id| math::value_args(math::Function::of(id)),
        evaluate: Some(scalar_hook!(math_scalar: math::evaluate)),
        evaluate_ast: None,
        array: None,
    },
    Family {
        names: matrices::NAMES,
        module: Module::Math,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: |id| matrices::value_args(matrices::Function::of(id)),
        evaluate: None,
        evaluate_ast: Some(ast_hook!(matrices_ast: matrices::evaluate_ast)),
        array: Some(array_hooks!(matrices_array: matrices::evaluate_matrix, sized by size_bound)),
    },
    Family {
        names: random_array::NAMES,
        module: Module::Math,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: EVERY_ARGUMENT,
        evaluate: None,
        evaluate_ast: Some(ast_hook!(random_array_ast: random_array::evaluate_ast)),
        array: Some(array_hooks!(random_array_array: random_array::evaluate_matrix, unsized)),
    },
    Family {
        names: regression::NAMES,
        module: Module::Stats,
        reference_cells: |id| regression::reads_cells_as_references(regression::Function::of(id)),
        value_args: |id| regression::value_args(regression::Function::of(id)),
        evaluate: Some(scalar_hook!(regression_scalar: regression::evaluate)),
        evaluate_ast: None,
        array: Some(
            array_hooks!(regression_array: regression::evaluate_array, sized by size_bound),
        ),
    },
    Family {
        names: text::NAMES,
        module: Module::Text,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: |id| text::value_args(text::Function::of(id)),
        evaluate: None,
        evaluate_ast: Some(ast_hook!(text_ast: text::evaluate_ast)),
        array: Some(array_hooks!(text_array: text::evaluate_matrix, unsized)),
    },
    Family {
        names: web::NAMES,
        module: Module::Text,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: |id| web::value_args(web::Function::of(id)),
        evaluate: None,
        evaluate_ast: Some(ast_hook!(web_ast: web::evaluate_ast)),
        array: Some(array_hooks!(web_array: web::evaluate_matrix, unsized)),
    },
    Family {
        names: phonetic::NAMES,
        module: Module::Text,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: |id| phonetic::value_args(phonetic::Function::of(id)),
        evaluate: None,
        evaluate_ast: Some(ast_hook!(phonetic_ast: phonetic::evaluate_ast)),
        array: None,
    },
    Family {
        names: reshape::NAMES,
        module: Module::Array,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: |id| reshape::value_args(reshape::Function::of(id)),
        evaluate: None,
        evaluate_ast: None,
        array: Some(array_hooks!(reshape_array: reshape::evaluate, sized by size_bound)),
    },
    Family {
        names: pivot_data::NAMES,
        module: Module::Pivot,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: |_| pivot_data::VALUE_ARGS,
        evaluate: None,
        evaluate_ast: Some(ast_hook!(pivot_data_ast: pivot_data::evaluate_ast)),
        array: None,
    },
    Family {
        names: lambda::NAMES,
        module: Module::Lambda,
        reference_cells: NO_REFERENCE_CELLS,
        value_args: |id| lambda_value_args(lambda::Function::of(id)),
        evaluate: None,
        evaluate_ast: Some(ast_hook!(lambda_ast: lambda::evaluate, lambda::Invocation)),
        array: Some(array_hooks!(
            lambda_array: lambda::evaluate_matrix, lambda::Invocation,
            |store, id, arguments, sheet| {
                lambda::helper_bound(store, lambda::Function::of(id), arguments, sheet)
            }
        )),
    },
    Family {
        names: forecast_ets::NAMES,
        module: Module::Forecast,
        reference_cells: |_| true,
        value_args: |id| forecast_ets::value_args(forecast_ets::Function::of(id)),
        evaluate: Some(scalar_hook!(forecast_ets_scalar: forecast_ets::evaluate)),
        evaluate_ast: None,
        array: None,
    },
];

const FAMILY_SHIFT: u32 = 8;
const NAME_MASK: u16 = 0xff;

const _: () = {
    assert!(
        FAMILIES.len() <= 256,
        "a family index fits in the 8 bits above FAMILY_SHIFT"
    );
    let mut family = 0;
    while family < FAMILIES.len() {
        assert!(
            FAMILIES[family].names.len() <= 256,
            "a name index fits in NAME_MASK"
        );
        family += 1;
    }
};

/// The number of analysis functions, every family's names together.
const NAME_COUNT: usize = {
    let mut count = 0;
    let mut family = 0;
    while family < FAMILIES.len() {
        count += FAMILIES[family].names.len();
        family += 1;
    }
    count
};

/// Where each family's names start in `NAME_PROFILES`.
const FIRST_NAMES: [usize; FAMILIES.len()] = {
    let mut first = [0; FAMILIES.len()];
    let mut family = 1;
    while family < FAMILIES.len() {
        first[family] = first[family - 1] + FAMILIES[family - 1].names.len();
        family += 1;
    }
    first
};

/// Each analysis function's argument shape (`calc::profile_of`), family by
/// family; found from the names at compile time, so no name ships with it.
static NAME_PROFILES: [u8; NAME_COUNT] = {
    let mut profiles = [0; NAME_COUNT];
    let mut family = 0;
    while family < FAMILIES.len() {
        let mut index = 0;
        while index < FAMILIES[family].names.len() {
            profiles[FIRST_NAMES[family] + index] = profile_of(FAMILIES[family].names[index]);
            index += 1;
        }
        family += 1;
    }
    profiles
};

/// The index of analysis function `id`'s argument shape; 0 checks nothing.
pub(crate) fn profile(id: u16) -> u8 {
    FIRST_NAMES
        .get(usize::from(id >> FAMILY_SHIFT))
        .and_then(|first| NAME_PROFILES.get(first + usize::from(id & NAME_MASK)))
        .copied()
        .unwrap_or(0)
}

pub(crate) fn value_args(id: u16) -> ValueArgs {
    (family(id).value_args)(id)
}

// Finds the registry id of `input` at compile time, so the named ids below stay right when
// families or names move. An unregistered name panics, which fails the build.
#[expect(
    clippy::panic,
    reason = "only constants call it, so an unregistered name fails the build; the engine never runs it"
)]
const fn known_id(input: &str) -> u16 {
    let mut family = 0;

    while family < FAMILIES.len() {
        let mut index = 0;

        while index < FAMILIES[family].names.len() {
            let candidate = FAMILIES[family].names[index].as_bytes();
            let requested = input.as_bytes();
            let mut byte = 0;

            while byte < candidate.len()
                && byte < requested.len()
                && candidate[byte] == requested[byte]
            {
                byte += 1;
            }

            if byte == candidate.len() && byte == requested.len() {
                return ((family as u16) << FAMILY_SHIFT) | index as u16;
            }

            index += 1;
        }

        family += 1;
    }

    panic!("analysis name is not registered");
}

pub(crate) const AGGREGATE_ID: u16 = known_id("AGGREGATE");
pub(crate) const SUMSQ_ID: u16 = known_id("SUMSQ");
pub(crate) const SUMX2MY2_ID: u16 = known_id("SUMX2MY2");
pub(crate) const SUMX2PY2_ID: u16 = known_id("SUMX2PY2");
pub(crate) const SUMXMY2_ID: u16 = known_id("SUMXMY2");
pub(crate) const LAMBDA_ID: u16 = known_id("LAMBDA");
/// RANDARRAY draws from the store's generator, so it is volatile like RAND.
pub(crate) const RANDARRAY_ID: u16 = known_id("RANDARRAY");
pub(crate) const HSTACK_ID: u16 = known_id("HSTACK");
pub(crate) const SORTBY_ID: u16 = known_id("SORTBY");
/// `GETPIVOTDATA` reads pivot output through no reference; a pivot update
/// recalculates it (see `CellStore::settle_pivots`).
pub(crate) const GETPIVOTDATA_ID: u16 = known_id("GETPIVOTDATA");
pub(crate) const PERCENTILE_EXC_ID: u16 = known_id("PERCENTILE.EXC");
pub(crate) const QUARTILE_EXC_ID: u16 = known_id("QUARTILE.EXC");
pub(crate) const REGEXEXTRACT_ID: u16 = known_id("REGEXEXTRACT");
pub(crate) const REGEXREPLACE_ID: u16 = known_id("REGEXREPLACE");
pub(crate) const REGEXTEST_ID: u16 = known_id("REGEXTEST");
const MODE_ID: u16 = known_id("MODE");
const STDEV_ID: u16 = known_id("STDEV");
const STDEVP_ID: u16 = known_id("STDEVP");
const VAR_ID: u16 = known_id("VAR");
const VARP_ID: u16 = known_id("VARP");
const COVAR_ID: u16 = known_id("COVAR");
const FORECAST_ID: u16 = known_id("FORECAST");
const FORECAST_LINEAR_ID: u16 = known_id("FORECAST.LINEAR");
const INTERCEPT_ID: u16 = known_id("INTERCEPT");
const PEARSON_ID: u16 = known_id("PEARSON");
const RSQ_ID: u16 = known_id("RSQ");
const SLOPE_ID: u16 = known_id("SLOPE");
const STEYX_ID: u16 = known_id("STEYX");
const CHISQ_TEST_ID: u16 = known_id("CHISQ.TEST");
const CHITEST_ID: u16 = known_id("CHITEST");
const PROB_ID: u16 = known_id("PROB");
const T_TEST_ID: u16 = known_id("T.TEST");
const TTEST_ID: u16 = known_id("TTEST");
const XIRR_ID: u16 = known_id("XIRR");
const XNPV_ID: u16 = known_id("XNPV");

pub(crate) fn name(id: u16) -> &'static str {
    FAMILIES[usize::from(id >> FAMILY_SHIFT)].names[usize::from(id & NAME_MASK)]
}

pub(crate) fn lookup(input: &str) -> Option<u16> {
    // Compare bytes without allocating an uppercase copy of the input.
    FAMILIES
        .iter()
        .enumerate()
        .find_map(|(family_index, family)| {
            family
                .names
                .binary_search_by(|name| {
                    name.bytes()
                        .cmp(input.bytes().map(|byte| byte.to_ascii_uppercase()))
                })
                .ok()
                .map(|index| ((family_index as u16) << FAMILY_SHIFT) | index as u16)
        })
}

pub(crate) fn names() -> impl Iterator<Item = &'static str> {
    FAMILIES
        .iter()
        .flat_map(|family| family.names.iter().copied())
}

/// The module with the function's code.
pub(crate) fn module(id: u16) -> Module {
    family(id).module
}

pub(super) fn family(id: u16) -> &'static Family {
    &FAMILIES[usize::from(id >> FAMILY_SHIFT)]
}

/// Whether the module of `id`'s family is resident. Every call into a
/// family's evaluators asks first: the evaluators of a family that is not
/// resident are placeholders until the loader instantiates its module.
#[inline]
pub(crate) fn resident(id: u16) -> bool {
    crate::families::is_resident(module(id))
}

/// The array hooks of the family of `id` when they evaluate this call as an
/// array; `None` for a family without them or a call they leave scalar.
pub(super) fn array_hooks(
    id: u16,
    arguments: &[Ast],
    shapes: super::array::Shapes<'_>,
) -> Option<&'static ArrayHooks> {
    family(id)
        .array
        .as_ref()
        .filter(|hooks| (hooks.produces_array)(id, arguments, shapes))
}

pub(super) fn size_bound(
    store: &CellStore,
    id: u16,
    arguments: &[Ast],
    sheet: SheetHandle,
) -> SizeBound {
    match &family(id).array {
        Some(hooks) if resident(id) => (hooks.size_bound)(store, id, arguments, sheet),
        _ => SizeBound::UNKNOWN,
    }
}

pub(super) fn evaluate_scalar(id: u16, values: &FuncAccumulator) -> EvalResult {
    family(id)
        .evaluate
        .map_or(Value::Error(FormulaError::Name), |evaluate| {
            evaluate(id, values)
        })
}

pub(super) fn treats_cell_as_reference(id: u16) -> bool {
    (family(id).reference_cells)(id)
}

/// Whether the function reads every sheet of a 3-D reference, as `STDEV.S`
/// does.
pub(crate) const fn accepts_sheet_span(id: u16) -> bool {
    matches!(id, STDEV_ID | STDEVP_ID | VAR_ID | VARP_ID)
}

/// Whether the function reads a union as one list of values, as `MODE.SNGL`
/// does.
pub(crate) const fn accepts_union(id: u16) -> bool {
    matches!(id, MODE_ID | STDEV_ID | STDEVP_ID | VAR_ID | VARP_ID)
}

/// The sums over pairs of numbers.
const fn is_paired_sum(id: u16) -> bool {
    matches!(
        id,
        COVAR_ID
            | SUMX2MY2_ID
            | SUMX2PY2_ID
            | SUMXMY2_ID
            | FORECAST_ID
            | FORECAST_LINEAR_ID
            | INTERCEPT_ID
            | PEARSON_ID
            | RSQ_ID
            | SLOPE_ID
            | STEYX_ID
    )
}

/// Whether the function forecasts from a list of values and one of dates.
fn is_seasonal_forecast(id: u16) -> bool {
    matches!(family(id).module, Module::Forecast)
}

pub(super) fn pairing(id: u16) -> Pairing {
    match id {
        T_TEST_ID | TTEST_ID => Pairing::Filled,
        CHISQ_TEST_ID | CHITEST_ID | PROB_ID | XIRR_ID | XNPV_ID => Pairing::All,
        _ if is_paired_sum(id) || is_seasonal_forecast(id) => Pairing::Filled,
        _ => Pairing::None,
    }
}

/// Whether the function itself decides which argument's error it shows.
pub(super) fn keeps_errors(id: u16) -> bool {
    is_seasonal_forecast(id) || is_paired_sum(id)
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
