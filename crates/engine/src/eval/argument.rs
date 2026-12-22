//! What an argument evaluates to: a reference, an array or one value.
//!
//! Excel decides what a function reads from the value of an argument, not
//! from how it is written. A range, a name, `INDEX(A1:B4,0,1)`,
//! `IF(TRUE,A1:A4)`, `TAKE(A1:A4,2)` and a LAMBDA's parameter bound to a range
//! are references alike, whose rows can be hidden and whose cells hold
//! formulas. `A1:A4*1`, `+A1:A4`, `IFERROR(A1:A4,0)` and IF with an array
//! condition are arrays (verified in Excel 16.0.20625).

use crate::calc::{Ast, Func};
use crate::store::names::NameScope;
use crate::store::CellStore;
use crate::types::{CellRange, FormulaError, FormulaResult, Value, FORMULA_RECURSION_LIMIT};

use super::areas::intersected_cell;
use super::array::ast_produces_array;
use super::matrix::{intersection_range, range_from_ast, EvalMatrix};
use super::place::current_formula_origin;
use super::reference::{is_runtime_reference, range_ast};
use super::{expand_let_ast, EvalAt, EvalPass, ExpandedLet};

/// The cells a reference covers. None of them is read to find them.
pub(super) enum Reference {
    Range(CellRange),
    /// The areas of a union, in order.
    Union(Vec<CellRange>),
}

impl Reference {
    pub(super) fn areas(&self) -> &[CellRange] {
        match self {
            Self::Range(range) => std::slice::from_ref(range),
            Self::Union(areas) => areas,
        }
    }
}

/// What one argument evaluates to. An error is a [`Value`].
pub(super) enum Argument {
    Reference(Reference),
    Array(EvalMatrix),
    Value(Value),
}

impl Argument {
    pub(super) const fn error(error: FormulaError) -> Self {
        Self::Value(Value::Error(error))
    }

    fn range(range: FormulaResult<CellRange>) -> Self {
        range.map_or_else(Self::error, |found| {
            Self::Reference(Reference::Range(found))
        })
    }

    /// The reference, where only one will do: `#VALUE!` for an array or a
    /// value, and the error of an argument that is one.
    pub(super) fn into_reference(self) -> FormulaResult<Reference> {
        match self {
            Self::Reference(reference) => Ok(reference),
            Self::Value(Value::Error(error)) => Err(error),
            Self::Array(_)
            | Self::Value(Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank) => {
                Err(FormulaError::Value)
            }
        }
    }

    /// `@argument`: the cell of a reference in the formula's row or column,
    /// the top-left value of an array, or the value itself.
    pub(super) fn intersected(self) -> Self {
        match self {
            Self::Reference(Reference::Range(range)) => Self::range(
                intersected_cell(range, current_formula_origin())
                    .map(|(row, column)| CellRange::new(range.sheet, row, column, row, column))
                    .ok_or(FormulaError::Value),
            ),
            Self::Reference(Reference::Union(_)) => Self::error(FormulaError::Value),
            Self::Array(matrix) => Self::Value(matrix.into_first()),
            Self::Value(value) => Self::Value(value),
        }
    }

    /// The node that evaluates to this again, for a call that takes the
    /// argument as part of its tree.
    fn into_node(self) -> Ast {
        match self {
            Self::Reference(Reference::Range(range)) => range_ast(range),
            Self::Reference(Reference::Union(areas)) => {
                Ast::call(Func::Union, areas.into_iter().map(range_ast).collect())
            }
            Self::Array(matrix) => matrix.into_node(),
            Self::Value(value) => super::lift::literal(&value),
        }
    }
}

/// A call that can return a reference, and its parts.
#[derive(Clone, Copy)]
pub(super) struct ReferenceCall<'a> {
    node: &'a Ast,
    pub(super) func: Func,
    pub(super) arguments: &'a [Ast],
}

/// The argument whose cells a call of `func` returns some of, when that
/// argument is a reference.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other function returns values, or one of its arguments whole"
)]
const fn source_argument(func: Func) -> Option<usize> {
    match func {
        Func::Index | Func::Take | Func::Drop | Func::TrimRange => Some(0),
        Func::XLookup => Some(2),
        _ => None,
    }
}

/// Whether evaluating `ast` can give a reference. `false` is certain: the
/// node gives an array or a value, so its own evaluation, which keeps what a
/// LET binding computed, is the one to run.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node and function gives an array or a value; listing the other Ast and Func variants adds nothing"
)]
fn can_be_reference(ast: &Ast, names: NameScope<'_>) -> bool {
    match ast {
        Ast::Cell(..)
        | Ast::AbsCell(..)
        | Ast::SheetCell(_)
        | Ast::Range(..)
        | Ast::AbsRange(..)
        | Ast::SheetRange(_)
        | Ast::Structured(_)
        | Ast::InvalidRef => true,
        Ast::DefinedName(id, _) => {
            let name = names.read(*id);
            name.range().is_some()
                || name
                    .with_formula(|formula| can_be_reference(formula, names))
                    .unwrap_or_default()
        }
        Ast::LetSlot { expression, .. } => can_be_reference(expression, names),
        #[cfg(feature = "analysis")]
        Ast::Parameter { .. } => true,
        #[cfg(feature = "analysis")]
        Ast::UnknownFunc(call) => call.name == super::analysis::lambda::CALL,
        Ast::Func(func, arguments, _) => {
            if let Some(source) = source_argument(*func) {
                return arguments
                    .get(source)
                    .is_some_and(|argument| can_be_reference(argument, names));
            }
            match func {
                Func::AnchorArray | Func::Union | Func::Intersect | Func::Single => true,
                Func::Let | Func::If | Func::Ifs | Func::Switch | Func::Choose => arguments
                    .iter()
                    .any(|argument| can_be_reference(argument, names)),
                runtime => is_runtime_reference(*runtime),
            }
        }
        _ => false,
    }
}

impl CellStore {
    /// Evaluates `argument` once and tells whether it is a reference. A
    /// reference's cells are not read. A 3-D reference is `#VALUE!`: only the
    /// aggregates that Excel lets read one take it (`areas.rs`).
    pub(super) fn eval_argument(
        &self,
        argument: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Argument {
        if at.depth > FORMULA_RECURSION_LIMIT {
            return Argument::error(FormulaError::Num);
        }
        let names = self.name_scope(at.sheet);
        if let Some(range) = range_from_ast(argument, names) {
            return Argument::range(Ok(range));
        }
        if !can_be_reference(argument, names) {
            return self.eval_computed(argument, at, pass);
        }
        self.eval_returned_reference(argument, at, pass)
    }

    /// An argument that is neither a written reference nor a call that can
    /// return one: an array or a value.
    fn eval_computed(&self, argument: &Ast, at: EvalAt, pass: &mut EvalPass<'_>) -> Argument {
        let EvalAt { sheet, depth } = at;
        if ast_produces_array(argument, pass.shapes(self.name_scope(sheet))) {
            if let Some(result) = self.eval_dynamic_array(argument, sheet, pass, depth) {
                return result
                    .and_then(|matrix| matrix.validate_copies(2).map(|()| matrix))
                    .map_or_else(Argument::error, Argument::Array);
            }
        }
        Argument::Value(self.eval_ast(argument, sheet, pass, depth))
    }

    /// [`Self::eval_argument`] of a node that [`can_be_reference`]. A written
    /// reference doesn't reach it.
    fn eval_returned_reference(
        &self,
        argument: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Argument {
        match argument {
            Ast::InvalidRef | Ast::SheetCell(_) | Ast::SheetRange(_) => {
                Argument::error(FormulaError::Ref)
            }
            Ast::LetSlot { expression, .. } => self.eval_argument(expression, at.deeper(), pass),
            Ast::DefinedName(id, _) => {
                let formula = self.name_scope(at.sheet).read(*id).placed_formula();
                match formula {
                    Some(expression) => self.eval_argument(&expression, at.deeper(), pass),
                    None => self.eval_computed(argument, at, pass),
                }
            }
            #[cfg(feature = "analysis")]
            Ast::Parameter { .. } => {
                match super::analysis::lambda::parameter_reference(
                    pass.results.call_frame(),
                    argument,
                ) {
                    Some(range) => Argument::range(Ok(range)),
                    None => self.eval_computed(argument, at, pass),
                }
            }
            #[cfg(feature = "analysis")]
            Ast::UnknownFunc(call) => super::analysis::lambda::call_argument(
                self,
                &call.args,
                at,
                pass,
                &mut |body, inner, pass| self.eval_argument(body, inner, pass),
            ),
            Ast::Func(func, arguments, _) => {
                let call = ReferenceCall {
                    node: argument,
                    func: *func,
                    arguments,
                };
                match source_argument(*func).and_then(|source| arguments.get(source)) {
                    Some(source) => self.eval_selection(call, source, at, pass),
                    None => self.eval_reference_call(call, at, pass),
                }
            }
            _ => self.eval_computed(argument, at, pass),
        }
    }

    /// `call`, a call of `func` that returns a reference or one of its
    /// arguments.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "`can_be_reference` lists the functions that reach here; the rest are the branching functions"
    )]
    fn eval_reference_call(
        &self,
        call: ReferenceCall<'_>,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Argument {
        let ReferenceCall {
            node,
            func,
            arguments,
        } = call;
        match func {
            runtime if is_runtime_reference(runtime) => {
                Argument::range(self.runtime_range(runtime, arguments, at.deeper(), pass))
            }
            Func::AnchorArray => Argument::range(
                range_from_ast(
                    &self.spill_reference(arguments, at.sheet),
                    self.name_scope(at.sheet),
                )
                .ok_or(FormulaError::Ref),
            ),
            Func::Union => self
                .union_areas(arguments, at.deeper(), pass)
                .map_or_else(Argument::error, |areas| {
                    Argument::Reference(Reference::Union(areas))
                }),
            Func::Intersect => {
                Argument::range(intersection_range(arguments, self.name_scope(at.sheet)))
            }
            Func::Single => match arguments {
                [operand] => self.eval_argument(operand, at.deeper(), pass).intersected(),
                _ => Argument::error(FormulaError::Value),
            },
            Func::Let => match expand_let_ast(arguments) {
                Ok(ExpandedLet { ast, .. })
                    if !can_be_reference(&ast, self.name_scope(at.sheet)) =>
                {
                    self.eval_computed(node, at, pass)
                }
                Ok(ExpandedLet { ast, slots }) => {
                    let enclosing = pass.results.let_frame_mut().open_expanded(slots);
                    let evaluated = self.eval_argument(&ast, at.deeper(), pass);
                    pass.results.let_frame_mut().close_expanded(enclosing);
                    evaluated
                }
                Err(error) => Argument::error(error),
            },
            branching => match self.returned_argument(branching, arguments, at, pass) {
                // As in Excel, an empty branch gives 0.
                Some(Ok(Ast::Missing)) => Argument::Value(Value::Number(0.0)),
                Some(Ok(returned)) => self.eval_argument(returned, at.deeper(), pass),
                Some(Err(value)) => Argument::Value(value),
                None => self.eval_computed(node, at, pass),
            },
        }
    }

    /// The areas of a union's `parts`, in order. Each part must be a
    /// reference.
    fn union_areas(
        &self,
        parts: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<Vec<CellRange>> {
        let mut areas = Vec::with_capacity(parts.len());
        for part in parts {
            match self.eval_argument(part, at, pass).into_reference()? {
                Reference::Range(range) => areas.push(range),
                Reference::Union(inner) => areas.extend(inner),
            }
        }
        Ok(areas)
    }

    /// INDEX, TAKE, DROP, TRIMRANGE or XLOOKUP, which returns part of its
    /// argument `source`: a reference when that is one, else values. The
    /// source is evaluated once, and the call reads what it gave.
    fn eval_selection(
        &self,
        call: ReferenceCall<'_>,
        source: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Argument {
        let evaluated = match self.eval_argument(source, at.deeper(), pass) {
            Argument::Reference(reference) => {
                return self.selected_reference(call, reference, at, pass);
            }
            // `DROP(INDEX(A1:A3,9),1)` is INDEX's #REF!.
            Argument::Value(Value::Error(error)) => return Argument::error(error),
            evaluated @ (Argument::Array(_) | Argument::Value(_)) => evaluated.into_node(),
        };
        let resolved = call
            .arguments
            .iter()
            .map(|argument| {
                if std::ptr::eq(argument, source) {
                    evaluated.clone()
                } else {
                    argument.clone()
                }
            })
            .collect();
        self.eval_computed(&Ast::call(call.func, resolved), at, pass)
    }

    /// The part of `source` that `call` returns.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "`source_argument` lists the functions that reach here"
    )]
    fn selected_reference(
        &self,
        call: ReferenceCall<'_>,
        source: Reference,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Argument {
        let ReferenceCall {
            func, arguments, ..
        } = call;
        if func == Func::Index {
            return Argument::range(self.index_reference(arguments, &source, at, pass));
        }
        let Reference::Range(range) = source else {
            return Argument::error(FormulaError::Value);
        };
        match func {
            Func::XLookup => self.xlookup_reference(arguments, range, at, pass),
            Func::TrimRange => Argument::range(self.trim_reference(arguments, range, at, pass)),
            _ => Argument::range(self.cut_reference(call, range, at, pass)),
        }
    }
}
