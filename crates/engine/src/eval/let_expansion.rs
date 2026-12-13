//! LET expansion: a LET call written out as one expression tree whose
//! binding uses carry the slot their value is kept in.

use crate::calc::{Ast, Func};
use crate::types::{FormulaError, FormulaResult};

#[cfg(feature = "analysis")]
use super::analysis;
use super::{LET_BINDING_LIMIT, LET_EXPANDED_NODE_LIMIT};

/// One LET binding in scope during an expansion.
#[derive(Clone, Copy)]
struct LetBinding<'a> {
    name: &'a str,
    expression: &'a Ast,
    /// How many earlier bindings its expression can see.
    visible: usize,
    /// The slot its value is kept in.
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

/// A LET call expanded into one expression tree.
pub(super) struct ExpandedLet {
    /// The tree, where every binding use carries the slot its value is kept in.
    pub(super) ast: Ast,
    /// How many slots the tree holds.
    pub(super) slots: u32,
}

/// Expands a LET call into one expression tree.
pub(super) fn expand_let_ast(arguments: &[Ast]) -> FormulaResult<ExpandedLet> {
    let mut expansion = LetExpansion::with_capacity(arguments.len().div_euclid(2))?;
    let ast = expansion.expand_args(arguments, 0)?;
    Ok(ExpandedLet {
        ast,
        slots: expansion.next_slot,
    })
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
        | Ast::LetSlot { .. }
        | Ast::Array { .. } => None,
        #[cfg(feature = "analysis")]
        Ast::Parameter { .. } | Ast::Lambda(_) | Ast::RegexPattern(_) => None,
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
        reason = "two Ast variants exist only with the analysis feature, so a full list differs by build; every node other than a name rejects the LET"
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
            return Ok(Ast::LetSlot {
                slot: binding.slot,
                expression: Box::new(expression),
            });
        }
        self.count_node()?;
        #[cfg(feature = "analysis")]
        if let Ast::UnknownFunc(call) = ast {
            if let Some(binding) = self.binding(&call.name) {
                return self.expand_bound_call(binding, &call.args, lambdas);
            }
        }
        self.expand_children(ast, lambdas)
    }

    /// A call of a LET-bound LAMBDA by its name, as a call of the expanded
    /// LAMBDA with the expanded arguments.
    #[cfg(feature = "analysis")]
    fn expand_bound_call(
        &mut self,
        binding: LetBinding<'a>,
        arguments: &'a [Ast],
        lambdas: u16,
    ) -> Result<Ast, FormulaError> {
        let mut invocation = vec![self.expand_binding(binding, lambdas)?];
        invocation.extend(self.expand_list(arguments, lambdas)?);
        Ok(Ast::UnknownFunc(Box::new(crate::calc::UnknownCall {
            name: analysis::lambda::CALL.into(),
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

    /// `ast` with each child expanded.
    fn expand_children(&mut self, ast: &'a Ast, lambdas: u16) -> Result<Ast, FormulaError> {
        Ok(match ast {
            // The body sits one LAMBDA deeper; the expansion is this tree's own
            // definition.
            #[cfg(feature = "analysis")]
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
            other => other.clone(),
        })
    }
}

/// Makes the parameter uses in `ast` that reach outside it reach `by`
/// LAMBDAs further out, for a copy placed under `by` more LAMBDAs.
#[cfg(feature = "analysis")]
fn shift_parameters(ast: &mut Ast, by: u16) {
    fn shift(ast: &mut Ast, by: u16, inside: u16) {
        match ast {
            Ast::Parameter { depth, .. } if *depth >= inside => *depth += by,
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
            | Ast::LetSlot { .. }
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

#[cfg(not(feature = "analysis"))]
const fn shift_parameters(_ast: &mut Ast, _by: u16) {}
