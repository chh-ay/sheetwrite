//! AGGREGATE applies a built-in aggregate after it removes error values,
//! hidden rows, and nested SUBTOTAL or AGGREGATE results, as its options say.

use crate::calc::{Ast, Func};
use crate::row_visibility::SkippedRows;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellRange, EvalResult, FormulaError, Value};

use super::super::argument::{Argument, Reference};
use super::super::functions::{apply_func, FuncAccumulator};
use super::super::matrix::optional_ast;
use super::super::range_view::RangeView;
use super::super::subtotal::SkippedCells;
use super::super::value::number_from_value;
use super::super::{EvalAt, EvalPass};

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    AGGREGATE,
}

const FUNCTION_ARGUMENT: usize = 0;
const OPTIONS_ARGUMENT: usize = 1;
const FIRST_DATA_ARGUMENT: usize = 2;
/// The array form takes the function, the options, one array, and `k`.
const ARRAY_FORM_ARGUMENT_COUNT: usize = 4;
const MAX_ARGUMENT_COUNT: usize = 253;
const FIRST_ARRAY_FORM_FUNCTION: i64 = 14;

struct Options {
    ignores_errors: bool,
    skipped: SkippedCells,
}

/// AGGREGATE's two forms, which its function number chooses.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    /// Functions 1 to 13: up to 252 references.
    Reference,
    /// Functions 14 to 19: one reference or array, and `k`.
    Array,
}

impl Options {
    /// `value`, or a blank for an error these options ignore.
    fn kept(&self, value: Value) -> Value {
        if self.ignores_errors && matches!(value, Value::Error(_)) {
            Value::Blank
        } else {
            value
        }
    }

    /// Options 0 to 3 ignore nested subtotals. Options 2, 3, 6, and 7 ignore
    /// errors. The odd options ignore hidden rows, whether a filter, a
    /// collapsed group or the user hid them.
    fn from_code(code: i64) -> Option<Self> {
        (0..=7).contains(&code).then_some(Self {
            ignores_errors: matches!(code, 2 | 3 | 6 | 7),
            skipped: SkippedCells {
                rows: (code.rem_euclid(2) == 1).then_some(SkippedRows::Hidden),
                nested_subtotals: code <= 3,
            },
        })
    }
}

const fn operation(function_number: i64) -> Option<Func> {
    Some(match function_number {
        1 => Func::Average,
        2 => Func::Count,
        3 => Func::CountA,
        4 => Func::Max,
        5 => Func::Min,
        6 => Func::Product,
        7 => Func::StdevS,
        8 => Func::StdevP,
        9 => Func::Sum,
        10 => Func::VarS,
        11 => Func::VarP,
        12 => Func::Median,
        13 => Func::ModeSngl,
        14 => Func::Large,
        15 => Func::Small,
        16 => Func::PercentileInc,
        17 => Func::QuartileInc,
        18 => Func::Analysis(super::PERCENTILE_EXC_ID),
        19 => Func::Analysis(super::QUARTILE_EXC_ID),
        _ => return None,
    })
}

pub(crate) fn evaluate_ast(
    store: &CellStore,
    _: Function,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> EvalResult {
    let EvalAt { sheet, depth } = at;
    let mut context = Context {
        store,
        sheet,
        pass,
        depth,
    };
    match aggregate(arguments, &mut context) {
        Ok(value) => value,
        Err(error) => Value::Error(error),
    }
}

struct Context<'a, 'p> {
    store: &'a CellStore,
    sheet: SheetHandle,
    pass: &'a mut EvalPass<'p>,
    /// Depth of the AGGREGATE call; its arguments evaluate one level deeper.
    depth: usize,
}

impl Context<'_, '_> {
    fn scalar(&mut self, ast: &Ast) -> Value {
        self.store
            .eval_ast(ast, self.sheet, self.pass, self.depth + 1)
    }

    fn code(&mut self, ast: Option<&Ast>, default: i64) -> Result<i64, FormulaError> {
        match ast {
            Some(code_ast) => Ok(number_from_value(&self.scalar(code_ast))?.trunc() as i64),
            None => Ok(default),
        }
    }
}

fn aggregate(arguments: &[Ast], context: &mut Context<'_, '_>) -> Result<Value, FormulaError> {
    if arguments.len() <= FIRST_DATA_ARGUMENT || arguments.len() > MAX_ARGUMENT_COUNT {
        return Err(FormulaError::Value);
    }
    let function_number = context.code(optional_ast(arguments, FUNCTION_ARGUMENT), -1)?;
    let options = Options::from_code(context.code(optional_ast(arguments, OPTIONS_ARGUMENT), 0)?)
        .ok_or(FormulaError::Value)?;
    let func = operation(function_number).ok_or(FormulaError::Value)?;
    // PERCENTILE.EXC and QUARTILE.EXC live in the stats family.
    if let Func::Analysis(id) = func {
        if !super::resident(id) {
            return Err(FormulaError::Loading);
        }
    }
    let form = if function_number >= FIRST_ARRAY_FORM_FUNCTION {
        Form::Array
    } else {
        Form::Reference
    };
    let data = match form {
        Form::Array if arguments.len() != ARRAY_FORM_ARGUMENT_COUNT => {
            return Err(FormulaError::Value)
        }
        Form::Array => &arguments[FIRST_DATA_ARGUMENT..=FIRST_DATA_ARGUMENT],
        Form::Reference => &arguments[FIRST_DATA_ARGUMENT..],
    };
    let mut values = FuncAccumulator::default();
    for argument in data {
        push_data(argument, form, &options, context, &mut values)?;
    }
    if form == Form::Array {
        values.push_scalar(context.scalar(&arguments[FIRST_DATA_ARGUMENT + 1]))?;
        values.finish_arg_with_missing(1, 1, false)?;
    }
    Ok(apply_func(func, &values))
}

/// One data argument of AGGREGATE. Functions 1 to 13 read references only:
/// `=AGGREGATE(9,0,{1,2})` and `=AGGREGATE(4,6,A1:A2*1)` are `#VALUE!`. The
/// array form takes an array or a value too (verified in Excel 16.0.20625).
/// An error that is the argument itself is the result, whatever the options.
fn push_data(
    argument: &Ast,
    form: Form,
    options: &Options,
    context: &mut Context<'_, '_>,
    values: &mut FuncAccumulator,
) -> Result<(), FormulaError> {
    let at = EvalAt::new(context.sheet, context.depth + 1);
    let evaluated = context.store.eval_argument(argument, at, context.pass);
    match (form, evaluated) {
        (_, Argument::Reference(reference)) => push_reference(&reference, options, context, values),
        (Form::Array, Argument::Array(matrix)) => {
            values.reserve(matrix.values.len())?;
            for value in &matrix.values {
                values.push_range(options.kept(value.clone()))?;
            }
            values.finish_arg_with_missing(matrix.rows, matrix.columns, false)
        }
        (Form::Array, Argument::Value(value)) if !matches!(value, Value::Error(_)) => {
            values.push_range(value)?;
            values.finish_arg_with_missing(1, 1, false)
        }
        (Form::Array | Form::Reference, other) => other.into_reference().map(|_| ()),
    }
}

/// The areas of a reference as one argument. Ignored cells become blanks,
/// which every selectable function skips, and are not evaluated.
fn push_reference(
    reference: &Reference,
    options: &Options,
    context: &mut Context<'_, '_>,
    values: &mut FuncAccumulator,
) -> Result<(), FormulaError> {
    let mut count = 0;
    for &area in reference.areas() {
        count += push_area(area, options, context, values)?;
    }
    values.finish_arg_with_missing(count, 1, false)
}

/// The cells of `area`, and how many they are.
fn push_area(
    area: CellRange,
    options: &Options,
    context: &mut Context<'_, '_>,
    values: &mut FuncAccumulator,
) -> Result<usize, FormulaError> {
    let store = context.store;
    let view = RangeView::new(store, area, context.depth + 1)?;
    let (rows, columns) = view.shape();
    values.reserve(rows * columns)?;

    let Options { skipped, .. } = options;
    let mut hidden = skipped.hidden_rows(view.data);
    for (row, sheet_row) in (0..rows).zip(area.row_start..) {
        let is_hidden = hidden.skips(sheet_row);
        for (column, sheet_column) in (0..columns).zip(area.col_start..) {
            let is_skipped = is_hidden
                || skipped.skips_cell(view.data, sheet_row, sheet_column, &store.formula_slots);
            values.push_range(if is_skipped {
                Value::Blank
            } else {
                options.kept(view.cell(row, column, context.pass))
            })?;
        }
    }
    Ok(rows * columns)
}
