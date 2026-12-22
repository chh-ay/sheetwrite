//! REDUCE and SCAN: a LAMBDA called with an accumulator and each element of
//! an array in turn.

use super::*;

/// Whether REDUCE gives an array: its function's body does with the
/// accumulator shaped as the initial value and each element a scalar. An
/// accumulator becomes an array only through the body, so that body
/// produces one already (`REDUCE(1,{1,2,3},LAMBDA(a,b,SEQUENCE(b)))` has 3
/// rows in Excel).
pub(crate) fn reduce_produces_array<'a>(arguments: &'a [Ast], shapes: Shapes<'a>) -> bool {
    if shapes.nesting >= CALL_DEPTH_LIMIT {
        return false;
    }
    let [initial, _, function] = arguments else {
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
    body_produces_array(callee, created, &[accumulator, Kind::Scalar], shapes)
}

/// REDUCE: the accumulator can be an array, and its size can change from
/// one element to the next, as in Excel.
pub(super) fn reduce(
    context: &mut Context<'_, '_>,
    arguments: &[Ast],
) -> Result<EvalMatrix, FormulaError> {
    let [initial, source, function] = arguments else {
        return Err(FormulaError::Value);
    };
    let array = context.source(source)?;
    let mut accumulator = if matches!(initial, Ast::Missing) {
        Slot::element(Value::Blank)
    } else {
        context.bind(initial)?
    };
    let callee = context.callee(function)?;
    if callee.definition.parameters.len() != 2 {
        return Err(FormulaError::Value);
    }
    let mut slots = Vec::with_capacity(2);
    // A body's shape depends only on its parameters' kinds, so for two
    // one-value parameters it is decided once: walking it for each element
    // cost the reduce-lambda gate rows 14%.
    let mut scalar_call_is_array = None;
    for value in &array.values {
        let element = Slot::element(value.clone());
        let is_scalar_call = matches!((&accumulator, &element), (Slot::Value(_), Slot::Value(_)));
        slots.push(accumulator);
        slots.push(element);
        context.enter_call(&callee, &mut slots)?;
        let body = &callee.definition.body;
        let is_array = match (is_scalar_call, scalar_call_is_array) {
            (true, Some(decided)) => decided,
            (true, None) => {
                *scalar_call_is_array.insert(ast_produces_array(body, context.shapes()))
            }
            (false, _) => ast_produces_array(body, context.shapes()),
        };
        let result = if is_array {
            context
                .body_matrix(body)
                .map(|matrix| Slot::array(matrix, None))
        } else {
            Ok(Slot::element(context.body_scalar(body)))
        };
        context.leave_call();
        accumulator = result?;
    }
    match accumulator {
        Slot::Array {
            rows,
            columns,
            values,
            ..
        } => Ok(EvalMatrix::new(rows, columns, values.to_vec())),
        Slot::Value(value) | Slot::OneCell(value) => Ok(EvalMatrix::new(1, 1, vec![value])),
        Slot::Missing => Ok(EvalMatrix::new(1, 1, vec![Value::Blank])),
        Slot::Closure { .. } => Err(CalcReason::Lambda.error()),
        Slot::Shaped { .. } => Err(FormulaError::Value),
    }
}

/// SCAN: each accumulator must be one value; an array is #CALC!, as in
/// Excel.
pub(super) fn scan(
    context: &mut Context<'_, '_>,
    arguments: &[Ast],
) -> Result<EvalMatrix, FormulaError> {
    let [initial, source, function] = arguments else {
        return Err(FormulaError::Value);
    };
    let array = context.source(source)?;
    let mut accumulator = context.scalar(initial);
    let callee = context.callee(function)?;
    let mut results = Vec::with_capacity(array.values.len());
    let mut slots = Vec::with_capacity(2);
    for value in &array.values {
        slots.push(Slot::element(accumulator));
        slots.push(Slot::element(value.clone()));
        accumulator = context.invoke(&callee, &mut slots)?;
        results.push(accumulator.clone());
    }
    Ok(EvalMatrix::new(array.rows, array.columns, results))
}
