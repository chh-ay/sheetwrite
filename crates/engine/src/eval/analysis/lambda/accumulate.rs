use super::*;

/// REDUCE gives an array when its function's body does with the accumulator shaped as the initial
/// value and each element a scalar. An accumulator becomes an array only through the body, so that
/// body produces one already (`REDUCE(1,{1,2,3},LAMBDA(a,b,SEQUENCE(b)))` has 3 rows in Excel).
pub(super) fn reduce_produces_array<'a>(arguments: &'a [Ast], shapes: Shapes<'a>) -> bool {
    if shapes.nesting >= CALL_DEPTH_LIMIT {
        return false;
    }
    let [initial, source, function] = arguments else {
        return false;
    };
    let Some((callee, created)) = shapes.callee(function) else {
        return false;
    };
    if callee.parameters.len() != 2 {
        return false;
    }
    let accumulator = if matches!(initial, Ast::Missing) {
        Kind::Scalar
    } else {
        shapes.argument_kind(initial)
    };
    // Each entry of a list of references can be a range.
    let element = if may_be_reference_list(source, shapes) {
        Kind::Array
    } else {
        Kind::Scalar
    };
    body_produces_array(callee, created, &[accumulator, element], shapes)
}

/// The accumulator's size can change from one element to the next, as in Excel.
pub(super) fn reduce(
    context: &mut Context<'_, '_>,
    arguments: &[Ast],
) -> Result<EvalMatrix, FormulaError> {
    let [initial, source, function] = arguments else {
        return Err(FormulaError::Value);
    };
    let array = context.elements(source)?;
    let mut accumulator = if matches!(initial, Ast::Missing) {
        Slot::element(Value::Blank, None)
    } else {
        context.bind(initial)?
    };
    let callee = context.callee(function)?;
    if callee.definition.parameters.len() != 2 {
        return Err(FormulaError::Value);
    }
    let mut call = context.open(callee, 2)?;
    for index in 0..array.source.matrix.cell_count() {
        accumulator = call.accumulated([accumulator, array.element(index)])?;
    }
    match accumulator {
        Slot::Array { matrix, .. } => Ok(EvalMatrix::unshared(matrix)),
        Slot::Value(value, _) | Slot::OneCell(value, _) => Ok(EvalMatrix::one_value(value)),
        Slot::References(list) => Ok(list.values()),
        Slot::Missing => Ok(EvalMatrix::new(1, 1, vec![Value::Blank])),
        Slot::Closure { .. } => Err(CalcReason::Lambda.error()),
    }
}

/// Each accumulator must be one value; an array is #CALC!, as in Excel.
pub(super) fn scan(
    context: &mut Context<'_, '_>,
    arguments: &[Ast],
) -> Result<EvalMatrix, FormulaError> {
    let [initial, source, function] = arguments else {
        return Err(FormulaError::Value);
    };
    let array = context.elements(source)?;
    let mut accumulator = context.scalar(initial);
    let callee = context.callee(function)?;
    let count = array.source.matrix.cell_count();
    let mut results = Vec::with_capacity(count);
    let mut call = context.open(callee, 2)?;
    for index in 0..count {
        accumulator = call.value([Slot::element(accumulator, None), array.element(index)])?;
        results.push(accumulator.clone());
    }
    Ok(EvalMatrix::new(
        array.source.matrix.rows,
        array.source.matrix.columns,
        results,
    ))
}
