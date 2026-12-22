//! Whether an expression evaluates to an array, and the shape its tree
//! decides, before anything is evaluated: the checks every argument and
//! every spill decision start from.

use crate::calc::{Ast, Func, Gives, Shape};

use crate::eval::index::index_selects_whole_axis;

pub(crate) use crate::eval::analysis::lambda::Shapes;

/// Whether `ast` evaluates to an array. A LAMBDA parameter's shape comes
/// from `shapes`: [`Shapes::top`] outside every call. A value, a cell or a
/// written range, what most arguments are, is decided inline; every other
/// node takes [`node_produces_array`].
#[inline]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node takes the full walk; listing them here would only repeat it"
)]
pub(crate) fn ast_produces_array(ast: &Ast, shapes: Shapes<'_>) -> bool {
    match ast {
        Ast::Num(_) | Ast::Str(_) | Ast::Bool(_) | Ast::Cell(..) | Ast::AbsCell(..) => false,
        Ast::Range(..) | Ast::AbsRange(..) => true,
        _ => node_produces_array(ast, shapes),
    }
}

/// [`ast_produces_array`] for the hot argument checks: `shapes` is built only
/// when the node can't answer alone, because it writes a frame to the stack.
#[inline]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node takes the full walk; listing them here would only repeat it"
)]
pub(crate) fn produces_array_with<'a>(ast: &Ast, shapes: impl FnOnce() -> Shapes<'a>) -> bool {
    match ast {
        Ast::Num(_) | Ast::Str(_) | Ast::Bool(_) | Ast::Cell(..) | Ast::AbsCell(..) => false,
        Ast::Range(..) | Ast::AbsRange(..) => true,
        Ast::Func(_, _, shape)
        | Ast::Bin(_, _, _, shape)
        | Ast::Cmp(_, _, _, shape)
        | Ast::Neg(_, shape)
        | Ast::Pos(_, shape)
        | Ast::Percent(_, shape)
            if shape.get() != Shape::Dynamic =>
        {
            shape.get() == Shape::Array
        }
        _ => node_produces_array(ast, shapes()),
    }
}

/// [`ast_produces_array`] of any other node. A call or operator whose
/// [`Shape`] was decided when it was built answers without a walk; the
/// rest are decided here.
#[expect(clippy::wildcard_enum_match_arm, reason = "no other node is an array")]
fn node_produces_array(ast: &Ast, shapes: Shapes<'_>) -> bool {
    match ast {
        Ast::Func(_, _, shape)
        | Ast::Bin(_, _, _, shape)
        | Ast::Cmp(_, _, _, shape)
        | Ast::Neg(_, shape)
        | Ast::Pos(_, shape)
        | Ast::Percent(_, shape)
            if shape.get() != Shape::Dynamic =>
        {
            shape.get() == Shape::Array
        }
        Ast::Range(..) | Ast::AbsRange(..) | Ast::Array(_) => true,
        Ast::Parameter { .. } | Ast::UnknownFunc(_) => lambda_produces_array_family(ast, shapes),
        Ast::DefinedName(_, produces_array) => *produces_array,
        Ast::Structured(reference) => reference.row_start != reference.row_end,
        Ast::LetSlot { expression, .. } => ast_produces_array(expression, shapes),
        Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => {
            ast_produces_array(left, shapes) || ast_produces_array(right, shapes)
        }
        Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => {
            ast_produces_array(inner, shapes)
        }
        Ast::Func(func, arguments, _) => match func.behaviour().gives {
            Gives::Array | Gives::RangeAtRun => true,
            Gives::OneValue => crate::eval::lift::lifts(*func, arguments, shapes),
            Gives::WhatArgumentsGive => arguments
                .iter()
                .any(|argument| ast_produces_array(argument, shapes)),
            Gives::Selection => index_selects_whole_axis(arguments),
            Gives::OneForEachCell => arguments
                .first()
                .is_some_and(|reference| ast_produces_array(first_area(reference), shapes)),
            Gives::WhatLambdaGives => lambda_produces_array_family(ast, shapes),
        },
        _ => false,
    }
}

/// Out of line, so the checks of built-in calls stay small; the name's suffix
/// keeps wasm-opt from inlining it back.
#[inline(never)]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "only LAMBDA parameters, calls of a name and REDUCE reach here"
)]
fn lambda_produces_array_family(ast: &Ast, shapes: Shapes<'_>) -> bool {
    use crate::eval::analysis::lambda::{call_produces_array, reduce_produces_array, CALL};
    match ast {
        Ast::Parameter { depth, index, .. } => shapes.parameter_is_array(*depth, *index),
        Ast::UnknownFunc(call) if call.name == CALL => call_produces_array(&call.args, shapes),
        Ast::Func(func, arguments, _) => {
            reduce_produces_array(arguments, shapes)
                || crate::eval::lift::lifts(*func, arguments, shapes)
        }
        _ => false,
    }
}

/// The [`Shape`] of `ast` as far as the tree decides it: the shape a call or
/// operator was built with, and for any other node the one its kind gives.
/// A node that binding or a rewrite can still turn into an array (a name, a
/// structured or detached reference, a LET name, a LAMBDA parameter, an
/// unknown call) is [`Shape::Dynamic`].
pub(crate) fn node_shape(ast: &Ast) -> Shape {
    match ast {
        Ast::Range(..) | Ast::AbsRange(..) | Ast::Array(_) => Shape::Array,
        Ast::Func(_, _, shape)
        | Ast::Bin(_, _, _, shape)
        | Ast::Cmp(_, _, _, shape)
        | Ast::Neg(_, shape)
        | Ast::Pos(_, shape)
        | Ast::Percent(_, shape) => shape.get(),
        Ast::LetSlot { expression, .. } => node_shape(expression),
        Ast::Name(_)
        | Ast::DefinedName(..)
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::SheetRange(_)
        | Ast::SheetSpan(_)
        | Ast::UnknownFunc(_)
        | Ast::LetName { .. }
        | Ast::Parameter { .. } => Shape::Dynamic,
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Cell(..)
        | Ast::AbsCell(..)
        | Ast::SheetCell(_)
        | Ast::InvalidRef
        | Ast::Lambda(_)
        | Ast::RegexPattern(_) => Shape::Scalar,
    }
}

/// The first area of a union, or `reference` itself.
pub(in crate::eval) fn first_area(reference: &Ast) -> &Ast {
    if let Ast::Func(Func::Union, areas, _) = reference {
        areas.first().map_or(reference, first_area)
    } else {
        reference
    }
}

pub(in crate::eval) fn static_integer(ast: Option<&Ast>) -> Option<i64> {
    match ast? {
        Ast::Num(value)
            if value.is_finite() && *value >= i64::MIN as f64 && *value <= i64::MAX as f64 =>
        {
            Some(value.trunc() as i64)
        }
        Ast::Neg(inner, _) => static_integer(Some(inner)).and_then(i64::checked_neg),
        Ast::Pos(inner, _) => static_integer(Some(inner)),
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Name(_)
        | Ast::DefinedName(..)
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::Cell(..)
        | Ast::SheetCell(..)
        | Ast::AbsCell(..)
        | Ast::Range(..)
        | Ast::SheetRange(..)
        | Ast::AbsRange(..)
        | Ast::SheetSpan(_)
        | Ast::InvalidRef
        | Ast::Func(..)
        | Ast::UnknownFunc(..)
        | Ast::Bin(..)
        | Ast::Cmp(..)
        | Ast::Percent(..)
        | Ast::LetSlot { .. }
        | Ast::LetName { .. }
        | Ast::Array { .. }
        | Ast::Parameter { .. }
        | Ast::Lambda(_)
        | Ast::RegexPattern(_) => None,
    }
}

/// The [`Shape`] of a call of `func` with `args`, decided once when the call
/// is built ([`Ast::call`]). It follows `node_produces_array` arm by arm.
pub(crate) fn call_shape(func: Func, arguments: &[Ast]) -> Shape {
    match func.behaviour().gives {
        Gives::RangeAtRun | Gives::WhatLambdaGives => Shape::Dynamic,
        Gives::Array => Shape::Array,
        Gives::OneValue => Shape::any(
            arguments
                .iter()
                .enumerate()
                .filter(|&(index, _)| func.argument(index).runs_once_for_each())
                .map(|(_, argument)| node_shape(argument)),
        ),
        Gives::WhatArgumentsGive => Shape::any(arguments.iter().map(node_shape)),
        Gives::Selection if index_selects_whole_axis(arguments) => Shape::Array,
        Gives::Selection => Shape::Scalar,
        Gives::OneForEachCell => arguments
            .first()
            .map_or(Shape::Scalar, |reference| node_shape(first_area(reference))),
    }
}
