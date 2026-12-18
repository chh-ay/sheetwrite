//! Whether an expression evaluates to an array, and the shape its tree
//! decides, before anything is evaluated: the checks every argument and
//! every spill decision start from.

use crate::calc::{Ast, Func, Shape};
#[cfg(not(feature = "analysis"))]
use crate::store::names::NameScope;

use crate::eval::index::index_selects_whole_axis;

/// What shape checks know about LAMBDA parameters and the named LAMBDAs
/// they call; the default engine has no LAMBDA, so it knows nothing and
/// costs nothing. A defined name's own shape is marked on its use
/// ([`Ast::DefinedName`]), so no check reads it.
#[cfg(feature = "analysis")]
pub(crate) use crate::eval::analysis::lambda::Shapes;

#[cfg(not(feature = "analysis"))]
#[derive(Clone, Copy)]
pub(crate) struct Shapes<'a>(std::marker::PhantomData<&'a ()>);

#[cfg(not(feature = "analysis"))]
impl<'a> Shapes<'a> {
    /// A formula's own shape, outside every call. `_names` serves the
    /// analysis engine's named LAMBDA calls; this engine has none.
    pub(crate) const fn top(_names: NameScope<'a>) -> Self {
        Self(std::marker::PhantomData)
    }
}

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

/// [`ast_produces_array`] for the argument checks of every built-in call:
/// a value, a cell, a written range, or a call or operator whose [`Shape`]
/// was decided when it was built answers inline, and `shapes` is built only
/// for any other node. On the full engine a [`Shapes`] is a call frame and
/// scope written to the stack, not a free marker.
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
fn node_produces_array(ast: &Ast, _shapes: Shapes<'_>) -> bool {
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
        Ast::Func(
            Func::AnchorArray
            | Func::Offset
            | Func::Indirect
            | Func::RangeOp
            | Func::TrimRef(_)
            | Func::Intersect,
            ..,
        ) => true,
        // LAMBDA parameters, calls and the analysis functions whose shape is
        // decided when asked take one call out of line.
        #[cfg(feature = "analysis")]
        Ast::Parameter { .. } | Ast::UnknownFunc(_) | Ast::Func(Func::Analysis(_), ..) => {
            analysis_produces_array_family(ast, _shapes)
        }
        Ast::DefinedName(_, produces_array) => *produces_array,
        Ast::Structured(reference) => reference.row_start != reference.row_end,
        Ast::Range(..) | Ast::AbsRange(..) | Ast::Array(_) => true,
        Ast::LetSlot { expression, .. } => ast_produces_array(expression, _shapes),
        Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => {
            ast_produces_array(left, _shapes) || ast_produces_array(right, _shapes)
        }
        Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => {
            ast_produces_array(inner, _shapes)
        }
        Ast::Func(
            Func::Filter
            | Func::Sort
            | Func::Unique
            | Func::Transpose
            | Func::Sequence
            | Func::Take
            | Func::Drop
            | Func::ChooseCols
            | Func::ChooseRows
            | Func::TrimRange,
            ..,
        ) => true,
        Ast::Func(Func::Let, arguments, _) => arguments
            .iter()
            .any(|argument| ast_produces_array(argument, _shapes)),
        Ast::Func(Func::Index, arguments, _) => index_selects_whole_axis(arguments),
        Ast::Func(Func::FormulaText | Func::IsFormula, arguments, _) => arguments
            .first()
            .is_some_and(|reference| ast_produces_array(first_area(reference), _shapes)),
        // A selecting argument that is an array lifts the call; an array in
        // another argument is what the call can return.
        Ast::Func(
            Func::If | Func::IfError | Func::IfNa | Func::Ifs | Func::Switch | Func::Choose,
            arguments,
            _,
        ) => arguments
            .iter()
            .any(|argument| ast_produces_array(argument, _shapes)),
        // A function that takes one value, given an array there.
        Ast::Func(func, arguments, _) => crate::eval::lift::lifts(*func, arguments, _shapes),
        _ => false,
    }
}

/// [`node_produces_array`] of a LAMBDA parameter, a call of a name and an
/// analysis function call whose shape is decided when asked: a family with
/// array hooks, or an argument whose shape is. Out of line, so the checks of
/// built-in calls stay as small as on the default engine; the suffix keeps
/// wasm-opt from inlining it back.
#[cfg(feature = "analysis")]
#[inline(never)]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "only LAMBDA parameters, calls of a name and analysis calls reach here"
)]
fn analysis_produces_array_family(ast: &Ast, shapes: Shapes<'_>) -> bool {
    match ast {
        Ast::Parameter { depth, index, .. } => shapes.parameter_is_array(*depth, *index),
        Ast::UnknownFunc(call) if call.name == crate::eval::analysis::lambda::CALL => {
            crate::eval::analysis::lambda::produces_array(
                crate::eval::analysis::lambda::Invocation::Call,
                &call.args,
                shapes,
            )
        }
        Ast::Func(func @ Func::Analysis(id), arguments, _) => {
            crate::eval::analysis::array_hooks(*id, arguments, shapes).is_some()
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
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Cell(..)
        | Ast::AbsCell(..)
        | Ast::SheetCell(_)
        | Ast::InvalidRef => Shape::Scalar,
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
        | Ast::LetName { .. } => Shape::Dynamic,
        #[cfg(feature = "analysis")]
        Ast::Parameter { .. } => Shape::Dynamic,
        #[cfg(feature = "analysis")]
        Ast::Lambda(_) | Ast::RegexPattern(_) => Shape::Scalar,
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
        | Ast::Array { .. } => None,
        #[cfg(feature = "analysis")]
        Ast::Parameter { .. } | Ast::Lambda(_) | Ast::RegexPattern(_) => None,
    }
}

/// The [`Shape`] of a call of `func` with `args`, decided once when the call
/// is built ([`Ast::call`]). It follows `node_produces_array` arm by arm:
/// OFFSET, INDIRECT, `A1#` and a family with array hooks are decided when
/// asked, the array functions are arrays, LET and the branch functions are
/// arrays when an argument is, INDEX when it selects a whole row or column,
/// and every other function when an argument that takes one value is.
pub(crate) fn call_shape(func: Func, arguments: &[Ast]) -> Shape {
    match func {
        Func::AnchorArray | Func::Offset | Func::Indirect | Func::RangeOp | Func::TrimRef(_) => {
            Shape::Dynamic
        }
        #[cfg(feature = "analysis")]
        Func::Analysis(id) if crate::eval::analysis::family(id).array.is_some() => Shape::Dynamic,
        Func::Intersect
        | Func::Filter
        | Func::Sort
        | Func::Unique
        | Func::Transpose
        | Func::Sequence
        | Func::Take
        | Func::Drop
        | Func::ChooseCols
        | Func::ChooseRows
        | Func::TrimRange => Shape::Array,
        Func::Let
        | Func::If
        | Func::IfError
        | Func::IfNa
        | Func::Ifs
        | Func::Switch
        | Func::Choose => Shape::any(arguments.iter().map(node_shape)),
        Func::Index if index_selects_whole_axis(arguments) => Shape::Array,
        Func::Index => Shape::Scalar,
        // One result for each cell of the reference, or of a union's first
        // area.
        Func::FormulaText | Func::IsFormula => arguments
            .first()
            .map_or(Shape::Scalar, |reference| node_shape(first_area(reference))),
        _ => {
            let value_args = crate::eval::lift::value_args(func);
            Shape::any(
                arguments
                    .iter()
                    .enumerate()
                    .filter(|&(index, _)| value_args.takes(index))
                    .map(|(_, argument)| node_shape(argument)),
            )
        }
    }
}
