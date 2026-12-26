//! What an argument evaluates to. Whether it is a reference depends on its
//! value, not on how it is written: `INDEX(A1:B4,0,1)`, `IF(TRUE,A1:A4)` and a
//! LAMBDA parameter bound to a range are, `+A1:A4` and `IFERROR(A1:A4,0)` aren't.

use crate::calc::{lifted_args, Ast, Func, LAMBDA_CALL};
use crate::store::names::NameScope;
use crate::store::CellStore;
use crate::types::{CellRange, FormulaError, FormulaResult, Value, FORMULA_RECURSION_LIMIT};

use super::areas::intersected_cell;
use super::array::ast_produces_array;
use super::functions::{counts_empty_value, treats_cell_as_reference};
use super::matrix::{intersection_range, range_from_ast, EvalMatrix};
use super::place::current_formula_origin;
use super::reference::{is_runtime_reference, range_ast, reference_ast};
use super::reference_list::{lists_references, ReferenceList};
use super::shape::Extent;
use super::{EvalAt, EvalPass};

pub(super) enum Reference {
    Range(CellRange),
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

/// An error is a [`Value`].
pub(super) enum Argument {
    Reference(Reference),
    References(ReferenceList),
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

    pub(super) fn into_reference(self) -> FormulaResult<Reference> {
        match self {
            Self::Reference(reference) => Ok(reference),
            Self::Value(Value::Error(error)) => Err(error),
            Self::References(_)
            | Self::Array(_)
            | Self::Value(Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank) => {
                Err(FormulaError::Value)
            }
        }
    }

    pub(super) fn intersected(self) -> Self {
        match self {
            Self::Reference(Reference::Range(range)) => Self::range(
                intersected_cell(range, current_formula_origin())
                    .map(|(row, column)| CellRange::new(range.sheet, row, column, row, column))
                    .ok_or(FormulaError::Value),
            ),
            Self::Reference(Reference::Union(_)) => Self::error(FormulaError::Value),
            Self::References(list) => Self::range(list.first()),
            Self::Array(matrix) => Self::Value(matrix.into_first()),
            Self::Value(value) => Self::Value(value),
        }
    }

    pub(super) fn into_node(self) -> Ast {
        match self {
            Self::Reference(Reference::Range(range)) => reference_ast(range),
            Self::Reference(Reference::Union(areas)) => {
                Ast::call(Func::Union, areas.into_iter().map(range_ast).collect())
            }
            Self::References(list) => list.into_node(),
            Self::Array(matrix) => matrix.into_node(),
            Self::Value(value) => super::lift::literal(&value),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ReferenceCall<'a> {
    pub(super) node: &'a Ast,
    pub(super) func: Func,
    pub(super) arguments: &'a [Ast],
}

impl<'a> ReferenceCall<'a> {
    fn of(node: &'a Ast) -> Option<Self> {
        let Ast::Func(func, arguments, _) = node else {
            return None;
        };
        Some(Self {
            node,
            func: *func,
            arguments,
        })
    }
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

/// Whether `argument` of a call of `func` chooses which cells of the source
/// the call returns.
fn is_position(func: Func, argument: usize) -> bool {
    if func == Func::XLookup {
        matches!(argument, 0 | 4 | 5)
    } else {
        argument != 0
    }
}

/// Where a value that a function reads comes from: `AVERAGE` skips a text in a
/// cell and reads a typed one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ValueSource {
    Typed,
    Cell,
    Array,
}

pub(super) trait ArgumentList {
    /// Adds one value. An error value stops a list that doesn't keep errors.
    fn push_value(&mut self, value: Value, source: ValueSource) -> FormulaResult<()>;

    /// Adds the cells of `area`. Returns its shape in the list.
    fn push_area(
        &mut self,
        area: CellRange,
        depth: usize,
        store: &CellStore,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<Extent>;

    /// Adds the values of an array, or the one value it holds.
    fn push_matrix(&mut self, matrix: &EvalMatrix) -> FormulaResult<Extent> {
        let source = matrix.source();
        matrix.try_each(&mut |value| self.push_value(value, source))?;
        Ok(matrix.cells().size())
    }
}

#[derive(Clone, Copy)]
pub(super) struct ArgumentSlot<'a> {
    pub(super) func: Func,
    pub(super) index: usize,
    pub(super) argument: &'a Ast,
}

const fn may_pass_reference(argument: &Ast) -> bool {
    if let Ast::Func(called, ..) = argument {
        return can_return_reference(*called);
    }
    if let Ast::Array(constant) = argument {
        return constant.references.is_some();
    }

    matches!(
        argument,
        Ast::LetSlot { .. } | Ast::DefinedName(..) | Ast::Parameter { .. } | Ast::UnknownFunc(_)
    )
}

const fn can_return_reference(func: Func) -> bool {
    source_argument(func).is_some()
        || is_runtime_reference(func)
        || matches!(
            func,
            Func::AnchorArray
                | Func::Union
                | Func::Intersect
                | Func::Single
                | Func::Let
                | Func::If
                | Func::Ifs
                | Func::Switch
                | Func::Choose
        )
}

/// `false` is certain, `true` isn't.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node and function gives an array or a value; listing the other Ast and Func variants adds nothing"
)]
pub(super) fn can_be_reference(ast: &Ast, names: NameScope<'_>) -> bool {
    match ast {
        Ast::Cell(..)
        | Ast::AbsCell(..)
        | Ast::Detached(_)
        | Ast::Range(..)
        | Ast::AbsRange(..)
        | Ast::Structured(_)
        | Ast::Parameter { .. }
        | Ast::InvalidRef => true,
        Ast::Array(constant) => constant.references.is_some(),
        Ast::DefinedName(used, _) => {
            let name = names.read(*used);
            name.range().is_some()
                || name
                    .with_formula(|formula| can_be_reference(formula, names))
                    .unwrap_or_default()
        }

        Ast::LetSlot { expression, .. } => can_be_reference(expression, names),
        Ast::UnknownFunc(call) => call.name == LAMBDA_CALL,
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
    /// Adds an argument that may stand for a reference to `list`, for the functions that read a
    /// cell unlike a value: with an empty A1, `=AVERAGE(5,IF(TRUE,A1))` is 5 and `=AVERAGE(5,)` is
    /// 2.5. Returns `None` for any other argument, which isn't added.
    #[inline]
    pub(super) fn push_passed_argument(
        &self,
        slot: ArgumentSlot<'_>,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
        list: &mut dyn ArgumentList,
    ) -> Option<FormulaResult<Extent>> {
        // Asked first, because most arguments end here: the tables cost more.
        if !may_pass_reference(slot.argument) {
            return None;
        }

        let is_read_as_reference =
            treats_cell_as_reference(slot.func) && !lifted_args(slot.func).takes(slot.index);
        if is_read_as_reference {
            self.push_returned(slot, at, pass, list)
        } else {
            None
        }
    }

    /// Out of line: each caller is one of the engine's largest functions.
    #[inline(never)]
    fn push_returned(
        &self,
        slot: ArgumentSlot<'_>,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
        list: &mut dyn ArgumentList,
    ) -> Option<FormulaResult<Extent>> {
        let ArgumentSlot { func, argument, .. } = slot;
        let returned = match self.chosen_argument(argument, at, pass) {
            Some(Ok(Ast::Cell(row, column, flags))) => {
                let value = self.eval_placed_cell((*row, *column, *flags), at.deeper(), pass);
                return Some(
                    list.push_value(value, ValueSource::Cell)
                        .map(|()| Extent::CELL),
                );
            }
            Some(Ok(Ast::AbsCell(sheet_ref, row, column, flags))) => {
                let on_sheet = EvalAt::new(sheet_ref.handle, at.depth + 1);
                let value = self.eval_placed_cell((*row, *column, *flags), on_sheet, pass);
                return Some(
                    list.push_value(value, ValueSource::Cell)
                        .map(|()| Extent::CELL),
                );
            }
            Some(Ok(Ast::Missing)) => Argument::Value(Value::Blank),
            Some(Ok(chosen)) => {
                let evaluated = self.eval_argument(chosen, at, pass);
                let is_empty = matches!(evaluated, Argument::Value(Value::Blank));
                if is_empty && counts_empty_value(func, chosen) {
                    Argument::Value(Value::number(0.0))
                } else {
                    evaluated
                }
            }
            Some(Err(value)) => Argument::Value(value),
            None if can_be_reference(argument, self.name_scope(at.sheet)) => {
                self.eval_argument(argument, at, pass)
            }
            None => return None,
        };

        Some(match returned {
            Argument::Value(value) => list
                .push_value(value, ValueSource::Typed)
                .map(|()| Extent::CELL),
            Argument::Array(matrix) => list.push_matrix(&matrix),
            Argument::References(references) if lifted_args(func).reads_first_cells() => {
                list.push_matrix(&self.first_cells(&references, at, pass))
            }
            Argument::References(references) => list.push_matrix(&references.values()),
            Argument::Reference(Reference::Range(area)) => {
                list.push_area(area, at.depth, self, pass)
            }
            // Every other list takes several areas from a call, also where it
            // refuses them written: `=SUMSQ(5,IF(TRUE,(A1:A2,A2:A3)))`.
            Argument::Reference(Reference::Union(_)) if lifted_args(func).is_from_tool_pak() => {
                Err(FormulaError::Value)
            }
            Argument::Reference(Reference::Union(areas)) => areas
                .iter()
                .try_fold(0, |cells, &area| {
                    let extent = list.push_area(area, at.depth, self, pass)?;
                    Ok(cells + extent.rows * extent.columns)
                })
                .map(|rows| Extent { rows, columns: 1 }),
        })
    }

    /// The range that `argument` writes, without evaluating it; `None` past the depth limit, too.
    #[inline]
    pub(super) fn written_range(&self, argument: &Ast, at: EvalAt) -> Option<CellRange> {
        if at.depth > FORMULA_RECURSION_LIMIT {
            return None;
        }

        range_from_ast(argument, self.name_scope(at.sheet))
    }

    /// Evaluates `argument` once, without reading a reference's cells.
    pub(super) fn eval_argument(
        &self,
        argument: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Argument {
        if at.depth > FORMULA_RECURSION_LIMIT {
            return Argument::error(FormulaError::Num);
        }

        if let Some(range) = self.written_range(argument, at) {
            return Argument::range(Ok(range));
        }

        if !can_be_reference(argument, self.name_scope(at.sheet)) {
            return self.eval_computed(argument, at, pass);
        }

        self.eval_returned_reference(argument, at, pass)
    }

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

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node gives an array or a value"
    )]
    fn eval_returned_reference(
        &self,
        argument: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Argument {
        match argument {
            Ast::InvalidRef | Ast::Detached(_) => Argument::error(FormulaError::Ref),

            // Its table has no such rows; `range_from_ast` found the others.
            Ast::Structured(reference) => Argument::range(reference.cells()),

            Ast::LetSlot { expression, .. } => self.eval_argument(expression, at.deeper(), pass),
            Ast::DefinedName(used, _) => {
                let formula = self.name_scope(at.sheet).read(*used).placed_formula();
                match formula {
                    Some(expression) => self.eval_argument(&expression, at.deeper(), pass),
                    None => self.eval_computed(argument, at, pass),
                }
            }

            Ast::Array(constant) => match ReferenceList::written_in(constant) {
                Some(list) => Argument::References(list),
                None => self.eval_computed(argument, at, pass),
            },

            Ast::Parameter { .. } => {
                match super::analysis::lambda::parameter_reference(
                    pass.results.call_frame(),
                    argument,
                ) {
                    Some(passed) => passed,
                    None => self.eval_computed(argument, at, pass),
                }
            }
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
                    None if lists_references(
                        *func,
                        arguments,
                        pass.shapes(self.name_scope(at.sheet)),
                    ) =>
                    {
                        self.listed_references(call, at, pass)
                    }
                    None => self.eval_reference_call(call, at, pass),
                }
            }
            _ => self.eval_computed(argument, at, pass),
        }
    }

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
            Func::Let => {
                let returned =
                    self.with_expanded_let(arguments, at.deeper(), pass, |tree, tree_pass| {
                        can_be_reference(&tree, self.name_scope(at.sheet))
                            .then(|| self.eval_argument(&tree, at.deeper(), tree_pass))
                    });

                match returned {
                    Ok(Some(evaluated)) => evaluated,
                    Ok(None) => self.eval_computed(node, at, pass),
                    Err(error) => Argument::error(error),
                }
            }
            branching => match self.returned_argument(branching, arguments, at, pass) {
                Some(Ok(Ast::Missing)) => Argument::Value(Value::Blank),
                Some(Ok(returned)) => self.eval_argument(returned, at.deeper(), pass),
                Some(Err(value)) => Argument::Value(value),
                None => self.eval_computed(node, at, pass),
            },
        }
    }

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

    fn eval_selection(
        &self,
        call: ReferenceCall<'_>,
        source: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Argument {
        let shapes = pass.shapes(self.name_scope(at.sheet));
        let has_several_positions = call.arguments.iter().enumerate().any(|(index, argument)| {
            is_position(call.func, index) && ast_produces_array(argument, shapes)
        });
        // INDEX and XLOOKUP give the values at several positions; the others give
        // one reference for each.
        if has_several_positions && matches!(call.func, Func::Index | Func::XLookup) {
            return self.eval_computed(call.node, at, pass);
        }

        let with_source = |node: &Ast| {
            let arguments = call.arguments.iter().map(|argument| {
                if std::ptr::eq(argument, source) {
                    node.clone()
                } else {
                    argument.clone()
                }
            });
            Ast::call(call.func, arguments.collect())
        };
        let evaluated = match self.eval_argument(source, at.deeper(), pass) {
            Argument::Reference(Reference::Range(range)) if has_several_positions => {
                let several = with_source(&reference_ast(range));
                return match ReferenceCall::of(&several) {
                    Some(resolved) => self.listed_references(resolved, at, pass),
                    None => Argument::error(FormulaError::Value),
                };
            }
            Argument::Reference(reference) => {
                return self.selected_reference(call, reference, at, pass);
            }
            Argument::References(list) => {
                let places = with_source(&list.places().into_node());
                let chosen = list.chosen(self.eval_computed(&places, at, pass));
                // `INDEX(list,2,1)` is the reference, `INDEX(list,2)` a list of it.
                return match chosen {
                    Argument::Reference(Reference::Range(range)) if call.arguments.len() == 2 => {
                        Argument::References(ReferenceList::one(range))
                    }
                    picked => picked,
                };
            }
            // `DROP(INDEX(A1:A3,9),1)` is INDEX's #REF!.
            Argument::Value(Value::Error(error)) if !has_several_positions => {
                return Argument::error(error);
            }
            evaluated @ (Argument::Array(_) | Argument::Value(_)) => evaluated.into_node(),
        };

        self.eval_computed(&with_source(&evaluated), at, pass)
    }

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
