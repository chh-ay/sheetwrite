//! LET expansion: a LET call written out as one expression tree whose
//! binding uses carry the slot their value is kept in.

use crate::calc::{Ast, Func, LAMBDA_CALL};
use crate::store::CellStore;
use crate::types::{FormulaError, FormulaResult, Value};

use super::lift::literal;
use super::matrix::range_from_ast;
use super::{EvalAt, EvalPass};

const LET_BINDING_LIMIT: usize = 126;
const LET_EXPANDED_NODE_LIMIT: usize = 16_384;

/// One LET binding in scope during an expansion.
#[derive(Clone, Copy)]
struct LetBinding<'a> {
    name: &'a str,
    expression: &'a Ast,
    /// How many earlier bindings its expression can see.
    visible: usize,
    slot: u32,
    /// How many LAMBDAs enclose it inside the expansion.
    bound_in: u16,
}

/// The state of one LET expansion: the bindings in scope, the nodes written
/// so far (bounded by `LET_EXPANDED_NODE_LIMIT`), and the next free slot.
struct LetExpansion<'a> {
    bindings: Vec<LetBinding<'a>>,
    nodes: usize,
    next_slot: u32,
}

pub(super) struct ExpandedLet {
    /// The tree, where every binding use carries the slot its value is kept in.
    pub(super) ast: Ast,
    slots: u32,
}

pub(super) fn expand_let_ast(arguments: &[Ast]) -> FormulaResult<ExpandedLet> {
    let mut expansion = LetExpansion::with_capacity(arguments.len().div_euclid(2))?;
    let ast = expansion.expand_args(arguments, 0)?;
    Ok(ExpandedLet {
        ast,
        slots: expansion.next_slot,
    })
}

impl CellStore {
    /// Runs `evaluate` on a LET written out as one tree, with its slots open.
    #[inline(never)]
    pub(super) fn with_expanded_let<T>(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
        evaluate: impl FnOnce(Ast, &mut EvalPass<'_>) -> T,
    ) -> FormulaResult<T> {
        let expanded = self.expand_let(arguments, at, pass)?;
        let enclosing = pass.results.let_frame_mut().open_expanded(expanded.slots);
        let result = evaluate(expanded.ast, pass);
        pass.results.let_frame_mut().close_expanded(enclosing);
        Ok(result)
    }

    /// The LET with `arguments` written out as one tree. Each use of a name
    /// copies its expression, so names that use earlier names twice grow the
    /// tree without limit; a LET too large for that has its names calculated
    /// first, and their values written instead.
    fn expand_let(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<ExpandedLet> {
        match expand_let_ast(arguments) {
            Err(FormulaError::Num) => Ok(ExpandedLet {
                ast: self.write_calculated_names(arguments, at, pass)?,
                slots: 0,
            }),
            expanded => expanded,
        }
    }

    /// Calculates each name once, in order, so all its uses see one value even
    /// when it is random.
    fn write_calculated_names(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<Ast> {
        let (result, bindings) = arguments.split_last().ok_or(FormulaError::Value)?;
        let mut writer = ValueWriter::default();

        for [name_node, expression] in bindings.as_chunks::<2>().0 {
            let name = used_let_name(name_node).ok_or(FormulaError::Value)?;
            let written = writer.write_into(expression.clone())?;
            let value = self.calculated_name(written, at, pass);
            writer.names.push(WrittenName::new(name, Some(value)));
        }

        writer.write_into(result.clone())
    }

    /// The value, array or reference `expression` gives. A LAMBDA is no value,
    /// and the other nodes that stay give the same result at every use.
    fn calculated_name(&self, expression: Ast, at: EvalAt, pass: &mut EvalPass<'_>) -> Ast {
        let names = self.name_scope(at.sheet);
        let stays = matches!(expression, Ast::Missing | Ast::Parameter { .. })
            || matches!(names.bound_value(&expression), Ast::Lambda(_))
            || range_from_ast(&expression, names).is_some();
        if stays {
            return expression;
        }

        // An inner LET can give a LAMBDA, which keeps the values of its names.
        if let Ast::Func(Func::Let, arguments, _) = &expression {
            if expand_let_ast(arguments).err() != Some(FormulaError::Value) {
                return match self.write_calculated_names(arguments, at.deeper(), pass) {
                    Ok(result) => self.calculated_name(result, at.deeper(), pass),
                    Err(error) => literal(&Value::Error(error)),
                };
            }
        }

        self.eval_argument(&expression, at.deeper(), pass)
            .into_node()
    }
}

struct WrittenName {
    name: Box<str>,
    /// `None` for a name of an inner LET, which stays a name.
    value: Option<Ast>,
    nodes: usize,
}

impl WrittenName {
    fn new(name: &str, value: Option<Ast>) -> Self {
        let nodes = value.as_ref().map_or(0, node_count);
        Self {
            name: name.into(),
            value,
            nodes,
        }
    }
}

fn node_count(ast: &Ast) -> usize {
    let mut count = 1;
    ast.any_child(&mut |child| {
        count += node_count(child);
        false
    });

    count
}

/// Writes the values of the names in scope into an expression. An inner LET
/// stays a call, which is written out on its own when it is calculated.
#[derive(Default)]
struct ValueWriter {
    names: Vec<WrittenName>,
    /// Nodes written so far: LAMBDAs that use earlier LAMBDAs twice still grow
    /// without limit.
    nodes: usize,
}

impl ValueWriter {
    fn write_into(&mut self, mut expression: Ast) -> FormulaResult<Ast> {
        self.write(&mut expression, 0)?;
        Ok(expression)
    }

    /// The innermost name in scope that `name` means, ignoring case.
    fn name_in_scope(&self, name: &str) -> Option<&WrittenName> {
        self.names
            .iter()
            .rev()
            .find(|written| written.name.eq_ignore_ascii_case(name))
    }

    /// The value of `name` for a place under `lambdas` LAMBDAs; `None` when it
    /// isn't in scope or stays a name.
    fn value_of(&mut self, name: &str, lambdas: u16) -> FormulaResult<Option<Ast>> {
        let Some(WrittenName {
            value: Some(value),
            nodes,
            ..
        }) = self.name_in_scope(name)
        else {
            return Ok(None);
        };

        let total = self.nodes + nodes;
        if total > LET_EXPANDED_NODE_LIMIT {
            return Err(FormulaError::Num);
        }

        let mut copy = value.clone();
        shift_parameters(&mut copy, lambdas);
        self.nodes = total;
        Ok(Some(copy))
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node only has its children written"
    )]
    fn write(&mut self, ast: &mut Ast, lambdas: u16) -> FormulaResult<()> {
        if let Some(name) = used_let_name(ast) {
            // A resolved name of an inner LET goes back to a plain one, because
            // that LET is written out again.
            *ast = match self.value_of(name, lambdas)? {
                Some(value) => value,
                None => Ast::Name(name.into()),
            };
            return Ok(());
        }

        match ast {
            Ast::Func(Func::Let, arguments, _) => {
                let mut written = std::mem::take(arguments);
                self.write_inner_let(&mut written, lambdas)?;
                *ast = Ast::call(Func::Let, written);
                Ok(())
            }
            Ast::Lambda(definition) => {
                let body = &mut std::rc::Rc::make_mut(definition).body;
                self.write(body, lambdas + 1)
            }
            Ast::UnknownFunc(call) => {
                let named_lambda = self.value_of(&call.name, lambdas)?;
                for argument in &mut call.args {
                    self.write(argument, lambdas)?;
                }

                if let Some(callee) = named_lambda {
                    let arguments = std::mem::take(&mut call.args);
                    call.name = LAMBDA_CALL.into();
                    call.args = std::iter::once(callee).chain(arguments).collect();
                }
                Ok(())
            }
            other => {
                let mut result = Ok(());
                other.fold_children_mut(&mut |child| {
                    result = result.and_then(|()| self.write(child, lambdas));
                    true
                });
                result
            }
        }
    }

    fn write_inner_let(&mut self, arguments: &mut [Ast], lambdas: u16) -> FormulaResult<()> {
        let outer_names = self.names.len();
        let (bindings, result) = arguments.as_chunks_mut::<2>();
        for [name, expression] in bindings {
            self.write(expression, lambdas)?;
            if let Some(written) = used_let_name(name) {
                let inner = WrittenName::new(written, None);
                *name = Ast::Name(inner.name.clone());
                self.names.push(inner);
            }
        }

        for expression in result {
            self.write(expression, lambdas)?;
        }

        self.names.truncate(outer_names);
        Ok(())
    }
}

/// Expands every LET reachable from `ast`, for the analysis passes that read
/// the expansion: dependency collection, volatility and array bounds.
pub(crate) fn expand_let_reachable_ast(ast: &Ast) -> Result<Ast, FormulaError> {
    LetExpansion::with_capacity(4)?.expand_node(ast, 0)
}

pub(super) fn valid_let_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first == '_' || first.is_ascii_alphabetic())
        && chars.all(|ch| ch == '_' || ch == '.' || ch.is_ascii_alphanumeric())
}

/// The LET name `ast` uses, kept by a resolved use as well as a plain name.
fn used_let_name(ast: &Ast) -> Option<&str> {
    match ast {
        Ast::Name(name) => Some(name.as_ref()),
        Ast::LetName { name, .. } => Some(&**name),
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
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
        | Ast::Neg(..)
        | Ast::Pos(..)
        | Ast::Percent(..)
        | Ast::Chain(..)
        | Ast::LetSlot { .. }
        | Ast::Array { .. }
        | Ast::Parameter { .. }
        | Ast::Lambda(_)
        | Ast::RegexPattern(_) => None,
    }
}

impl<'a> LetExpansion<'a> {
    fn with_capacity(bindings: usize) -> Result<Self, FormulaError> {
        let mut list = Vec::new();
        list.try_reserve(bindings)?;
        Ok(Self {
            bindings: list,
            nodes: 0,
            next_slot: 0,
        })
    }

    /// The innermost binding in scope named `name`, ignoring case.
    fn binding(&self, name: &str) -> Option<LetBinding<'a>> {
        self.bindings
            .iter()
            .rev()
            .find(|binding| binding.name.eq_ignore_ascii_case(name))
            .copied()
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every node other than a name rejects the LET"
    )]
    fn expand_args(&mut self, arguments: &'a [Ast], lambdas: u16) -> Result<Ast, FormulaError> {
        if arguments.len() < 3
            || arguments.len().is_multiple_of(2)
            || arguments.len().div_euclid(2) > LET_BINDING_LIMIT
        {
            return Err(FormulaError::Value);
        }
        let original_len = self.bindings.len();
        for pair in arguments[..arguments.len() - 1].as_chunks::<2>().0 {
            // A resolved LET keeps each binding's name in its `LetName`.
            let name = match &pair[0] {
                Ast::Name(name) => name.as_ref(),
                Ast::LetName { name, .. } => &**name,
                _ => {
                    self.bindings.truncate(original_len);
                    return Err(FormulaError::Value);
                }
            };
            if !valid_let_name(name) {
                self.bindings.truncate(original_len);
                return Err(FormulaError::Value);
            }
            let binding = LetBinding {
                name,
                expression: &pair[1],
                visible: self.bindings.len(),
                slot: self.next_slot,
                bound_in: lambdas,
            };
            self.next_slot = self.next_slot.checked_add(1).ok_or(FormulaError::Num)?;
            self.bindings.push(binding);
        }
        let result = self.expand_node(&arguments[arguments.len() - 1], lambdas);
        self.bindings.truncate(original_len);
        result
    }

    fn count_node(&mut self) -> Result<(), FormulaError> {
        self.nodes = self.nodes.checked_add(1).ok_or(FormulaError::Num)?;
        if self.nodes > LET_EXPANDED_NODE_LIMIT {
            Err(FormulaError::Num)
        } else {
            Ok(())
        }
    }

    /// `binding`'s expression expanded where it was written, with only the
    /// bindings it can see, then moved under `lambdas` LAMBDAs.
    fn expand_binding(
        &mut self,
        binding: LetBinding<'a>,
        lambdas: u16,
    ) -> Result<Ast, FormulaError> {
        let hidden = self.bindings.split_off(binding.visible);
        let expanded = self.expand_node(binding.expression, binding.bound_in);
        self.bindings.extend(hidden);
        let mut result = expanded?;
        shift_parameters(&mut result, lambdas - binding.bound_in);
        Ok(result)
    }

    /// Expands the LET bindings `ast` uses. `lambdas` counts the LAMBDAs
    /// around `ast` inside the expansion: a binding copied under more LAMBDAs
    /// than it was written under has its parameter uses reach that many
    /// further out.
    fn expand_node(&mut self, ast: &'a Ast, lambdas: u16) -> Result<Ast, FormulaError> {
        // A resolved use expands like the name it keeps.
        if let Some(binding) = used_let_name(ast).and_then(|name| self.binding(name)) {
            let expression = self.expand_binding(binding, lambdas)?;
            // `=LET(x,,EDATE(45000,x))` is `=EDATE(45000,)`.
            if matches!(expression, Ast::Missing) {
                return Ok(expression);
            }

            return Ok(Ast::LetSlot {
                slot: binding.slot,
                lambdas: lambdas - binding.bound_in,
                expression: Box::new(expression),
            });
        }
        self.count_node()?;
        if let Ast::UnknownFunc(call) = ast {
            if let Some(binding) = self.binding(&call.name) {
                return self.expand_bound_call(binding, &call.args, lambdas);
            }
        }
        self.expand_children(ast, lambdas)
    }

    /// A call of a LET-bound LAMBDA by its name, as a call of the expanded
    /// LAMBDA with the expanded arguments.
    fn expand_bound_call(
        &mut self,
        binding: LetBinding<'a>,
        arguments: &'a [Ast],
        lambdas: u16,
    ) -> Result<Ast, FormulaError> {
        let mut invocation = vec![self.expand_binding(binding, lambdas)?];
        invocation.extend(self.expand_list(arguments, lambdas)?);
        Ok(Ast::UnknownFunc(Box::new(crate::calc::UnknownCall {
            name: LAMBDA_CALL.into(),
            args: invocation.into(),
        })))
    }

    fn expand_list(
        &mut self,
        arguments: &'a [Ast],
        lambdas: u16,
    ) -> Result<Vec<Ast>, FormulaError> {
        arguments
            .iter()
            .map(|argument| self.expand_node(argument, lambdas))
            .collect()
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node has no children to expand"
    )]
    fn expand_children(&mut self, ast: &'a Ast, lambdas: u16) -> Result<Ast, FormulaError> {
        Ok(match ast {
            // The body sits one LAMBDA deeper; the expansion is this tree's own
            // definition.
            Ast::Lambda(definition) => {
                let body = self.expand_node(&definition.body, lambdas + 1)?;
                Ast::Lambda(std::rc::Rc::new(crate::calc::LambdaDefinition {
                    parameters: definition.parameters.clone(),
                    body,
                }))
            }
            Ast::Func(Func::Let, arguments, _) => return self.expand_args(arguments, lambdas),
            Ast::Func(func, arguments, _) => {
                Ast::call(*func, self.expand_list(arguments, lambdas)?.into())
            }
            Ast::UnknownFunc(call) => Ast::UnknownFunc(Box::new(crate::calc::UnknownCall {
                name: call.name.clone(),
                args: self.expand_list(&call.args, lambdas)?.into(),
            })),
            Ast::Bin(op, left, right, _) => Ast::bin(
                *op,
                Box::new(self.expand_node(left, lambdas)?),
                Box::new(self.expand_node(right, lambdas)?),
            ),
            Ast::Cmp(op, left, right, _) => Ast::cmp(
                *op,
                Box::new(self.expand_node(left, lambdas)?),
                Box::new(self.expand_node(right, lambdas)?),
            ),
            Ast::Neg(inner, _) => Ast::neg(Box::new(self.expand_node(inner, lambdas)?)),
            Ast::Pos(inner, _) => Ast::pos(Box::new(self.expand_node(inner, lambdas)?)),
            Ast::Percent(inner, _) => Ast::percent(Box::new(self.expand_node(inner, lambdas)?)),
            Ast::Chain(chain, _) => chain.try_map(|operand| self.expand_node(operand, lambdas))?,
            other => other.clone(),
        })
    }
}

/// Makes the parameters and LET names in `ast` that are bound outside it reach
/// `by` LAMBDAs further out, for a copy placed under `by` more LAMBDAs.
fn shift_parameters(ast: &mut Ast, by: u16) {
    fn shift(ast: &mut Ast, by: u16, inside: u16) {
        match ast {
            Ast::Parameter { depth, .. } if *depth >= inside => *depth += by,
            Ast::LetSlot {
                lambdas,
                expression,
                ..
            } => {
                if *lambdas >= inside {
                    *lambdas += by;
                }
                shift(expression, by, inside);
            }
            Ast::Lambda(definition) => {
                shift(&mut std::rc::Rc::make_mut(definition).body, by, inside + 1);
            }
            Ast::Num(_)
            | Ast::Str(_)
            | Ast::Bool(_)
            | Ast::Error(_)
            | Ast::Missing
            | Ast::Parameter { .. }
            | Ast::RegexPattern(_)
            | Ast::Name(_)
            | Ast::DefinedName(..)
            | Ast::UnresolvedStructured(_)
            | Ast::Structured(_)
            | Ast::Cell(..)
            | Ast::SheetCell(_)
            | Ast::AbsCell(..)
            | Ast::Range(..)
            | Ast::SheetRange(_)
            | Ast::AbsRange(..)
            | Ast::SheetSpan(_)
            | Ast::InvalidRef
            | Ast::Func(..)
            | Ast::UnknownFunc(_)
            | Ast::Bin(..)
            | Ast::Cmp(..)
            | Ast::Neg(..)
            | Ast::Pos(..)
            | Ast::Percent(..)
            | Ast::Chain(..)
            | Ast::LetName { .. }
            | Ast::Array(_) => {
                ast.fold_children_mut(&mut |child| {
                    shift(child, by, inside);
                    false
                });
            }
        }
    }
    if by > 0 {
        shift(ast, by, 0);
    }
}
