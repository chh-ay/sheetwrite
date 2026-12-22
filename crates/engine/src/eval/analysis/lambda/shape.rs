//! The shape and cell bound of a LAMBDA call or helper before it runs.

use super::*;

fn source_shape(context: &mut Context<'_, '_>, expression: &Ast) -> FormulaResult<ArrayShape> {
    if ast_produces_array(expression, context.shapes()) {
        context
            .store
            .matrix_shape(expression, context.sheet, context.pass)
    } else {
        Ok(ArrayShape::CELL)
    }
}

/// The shape of a LAMBDA call; `#GETTING_DATA` while the lambda family is not
/// resident.
pub(in crate::eval) fn shape(
    store: &CellStore,
    invocation: Invocation,
    arguments: &[Ast],
    sheet: SheetHandle,
    pass: &mut EvalPass<'_>,
) -> FormulaResult<ArrayShape> {
    if !crate::families::is_resident(Module::Lambda) {
        return Err(FormulaError::Loading);
    }
    shape_family(store, invocation, arguments, sheet, pass)
}

/// [`shape`] once the family is resident; the suffix keeps it out of line.
#[inline(never)]
fn shape_family(
    store: &CellStore,
    invocation: Invocation,
    arguments: &[Ast],
    sheet: SheetHandle,
    pass: &mut EvalPass<'_>,
) -> FormulaResult<ArrayShape> {
    pass.results.call_frame_mut().enter(SHAPE_LEVELS)?;
    let mut context = Context {
        store,
        sheet,
        pass,
        depth: 0,
    };
    let result = helper_shape(&mut context, invocation, arguments);
    context.pass.results.call_frame_mut().exit(SHAPE_LEVELS);
    result
}

fn helper_shape(
    context: &mut Context<'_, '_>,
    invocation: Invocation,
    arguments: &[Ast],
) -> FormulaResult<ArrayShape> {
    let (rows, columns) = match invocation {
        // The body's shape with each parameter's shape and no values. A
        // shape that needs a value, such as `SEQUENCE(x)`, comes from the
        // evaluation instead: this is the only place that evaluates a call
        // to size it, for an operator that needs both shapes first.
        Invocation::Call => {
            if let Some(shape) = context.static_call_shape(arguments)? {
                return Ok(shape);
            }
            let matrix = context.call_matrix(arguments)?;
            return ArrayShape::of(matrix.rows, matrix.columns);
        }
        Invocation::Helper(Function::MAKEARRAY) => {
            if arguments.len() != 3 {
                return Err(FormulaError::Value);
            }
            let affected = FormulaWork::default();
            let mut results = FormulaResults::default();
            let mut dimensions = EvalPass {
                affected: &affected,
                results: &mut results,
            };
            let mut sizes = Context {
                store: context.store,
                sheet: context.sheet,
                pass: &mut dimensions,
                depth: 0,
            };
            (
                sizes.dimension(&arguments[0])?,
                sizes.dimension(&arguments[1])?,
            )
        }
        Invocation::Helper(Function::MAP) => {
            if arguments.len() < 2 {
                return Err(FormulaError::Value);
            }
            let mut extent = (0, 0);
            for source in &arguments[..arguments.len() - 1] {
                let ArrayShape { rows, columns, .. } = source_shape(context, source)?;
                extent = (rows.max(extent.0), columns.max(extent.1));
            }
            extent
        }
        Invocation::Helper(Function::SCAN) => {
            if arguments.len() != 3 {
                return Err(FormulaError::Value);
            }
            let ArrayShape { rows, columns, .. } = source_shape(context, &arguments[1])?;
            (rows, columns)
        }
        Invocation::Helper(helper @ (Function::BYROW | Function::BYCOL)) => {
            if arguments.len() != 2 {
                return Err(FormulaError::Value);
            }
            let ArrayShape { rows, columns, .. } = source_shape(context, &arguments[0])?;
            if helper == Function::BYROW {
                (rows, 1)
            } else {
                (1, columns)
            }
        }
        // Each element can change the accumulator's size, so only the
        // evaluation sizes the result.
        Invocation::Helper(Function::REDUCE) => {
            let matrix = reduce(context, arguments)?;
            (matrix.rows, matrix.columns)
        }
        Invocation::Helper(Function::ISOMITTED | Function::LAMBDA) => {
            return Err(FormulaError::Value)
        }
    };
    Ok(ArrayShape {
        rows,
        columns,
        cells: EvalMatrix::validate_shape(rows, columns, 2, 0)?,
    })
}

/// The cell bound of a LAMBDA call; `#GETTING_DATA` while the lambda family is
/// not resident.
pub(crate) fn bound(
    store: &CellStore,
    invocation: Invocation,
    arguments: &[Ast],
    sheet: SheetHandle,
    pass: &mut EvalPass<'_>,
) -> Result<usize, FormulaError> {
    if !crate::families::is_resident(Module::Lambda) {
        return Err(FormulaError::Loading);
    }
    bound_family(store, invocation, arguments, sheet, pass)
}

/// [`bound`] once the family is resident; the suffix keeps it out of line.
#[inline(never)]
fn bound_family(
    store: &CellStore,
    invocation: Invocation,
    arguments: &[Ast],
    sheet: SheetHandle,
    pass: &mut EvalPass<'_>,
) -> Result<usize, FormulaError> {
    if invocation == Invocation::Call {
        // A call is sized from its parameters' shapes when that is enough;
        // otherwise the spill is charged for what the call's own evaluation
        // produces, so the body runs once.
        pass.results.call_frame_mut().enter(SHAPE_LEVELS)?;
        let mut context = Context {
            store,
            sheet,
            pass,
            depth: 0,
        };
        let shape = context.static_call_shape(arguments);
        context.pass.results.call_frame_mut().exit(SHAPE_LEVELS);
        return Ok(shape?.map_or(UNKNOWN_SIZE_PRECHARGE, |known| known.cells));
    }
    shape(store, invocation, arguments, sheet, pass).map(|shape| shape.cells)
}
