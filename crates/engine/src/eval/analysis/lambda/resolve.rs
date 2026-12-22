//! LAMBDA parameter resolution: each parameter use of a LAMBDA numbered by
//! its depth and index, LET names hiding parameters of the same name, and
//! the check that a parameter list can declare a LAMBDA.

use super::*;
use crate::calc::LAMBDA_CALL;

/// Numbers the parameter uses of every LAMBDA in `ast` (see
/// [`Ast::Parameter`]). A LET name hides a parameter of the same name, and a
/// call of a parameter, `f(2)`, becomes a call of its value. Parameters of a
/// LAMBDA that is not well formed stay names; its call reports the error.
pub(crate) fn resolve_parameters(ast: &mut Ast) {
    resolve_in(ast, &mut Vec::new());
}

/// A scope while resolving: a LAMBDA's parameters, or the names a LET binds.
struct Scope {
    names: Vec<Box<str>>,
    is_lambda: bool,
}

/// Where parameter `name` is declared, or `None` when no LAMBDA declares it
/// or a LET binding of that name hides it.
fn lookup(scopes: &[Scope], name: &str) -> Option<(u16, u16)> {
    let mut depth = 0u16;
    for scope in scopes.iter().rev() {
        if let Some(index) = scope
            .names
            .iter()
            .position(|declared| declared.eq_ignore_ascii_case(name))
        {
            return scope.is_lambda.then_some((depth, index as u16));
        }
        if scope.is_lambda {
            depth += 1;
        }
    }
    None
}

fn parameter(name: &str, (depth, index): (u16, u16)) -> Ast {
    Ast::Parameter {
        depth,
        index,
        name: name.into(),
    }
}

fn resolve_in(ast: &mut Ast, scopes: &mut Vec<Scope>) {
    match ast {
        Ast::Name(name) => {
            if let Some(found) = lookup(scopes, name) {
                *ast = parameter(name, found);
            }
        }
        Ast::Func(Func::Analysis(crate::eval::analysis::LAMBDA_ID), arguments, _) => {
            if let Some(definition) = resolve_lambda(arguments, scopes) {
                *ast = definition;
            }
        }
        // Already numbered when its own formula was entered.
        Ast::Lambda(_) => {}
        Ast::Func(Func::Let, arguments, _) => resolve_let(arguments, scopes),
        Ast::UnknownFunc(call) => {
            let crate::calc::UnknownCall {
                name,
                args: arguments,
            } = &mut **call;
            for argument in arguments.iter_mut() {
                resolve_in(argument, scopes);
            }
            if let Some(found) = lookup(scopes, name) {
                let mut call = Vec::with_capacity(arguments.len() + 1);
                call.push(parameter(name, found));
                call.extend(std::mem::take(arguments));
                *ast = Ast::UnknownFunc(Box::new(crate::calc::UnknownCall {
                    name: LAMBDA_CALL.into(),
                    args: call.into(),
                }));
            }
        }
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Parameter { .. }
        | Ast::RegexPattern(_)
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
        | Ast::Bin(..)
        | Ast::Cmp(..)
        | Ast::Neg(..)
        | Ast::Pos(..)
        | Ast::Percent(..)
        | Ast::Chain(..)
        | Ast::LetSlot { .. }
        | Ast::LetName { .. }
        | Ast::Array(_) => {
            ast.fold_children_mut(&mut |child| {
                resolve_in(child, scopes);
                false
            });
        }
    }
}

/// The shared definition of a well-formed LAMBDA, its body numbered; `None`
/// when its parameters cannot declare one, so it stays as written.
fn resolve_lambda(arguments: &mut Box<[Ast]>, scopes: &mut Vec<Scope>) -> Option<Ast> {
    let (body, declared) = arguments.split_last_mut()?;
    if !valid_parameters(declared) {
        return None;
    }
    let names = declared
        .iter()
        .filter_map(|parameter| {
            if let Ast::Name(name) = parameter {
                Some(name.clone())
            } else {
                None
            }
        })
        .collect();
    scopes.push(Scope {
        names,
        is_lambda: true,
    });
    resolve_in(body, scopes);
    scopes.pop();
    let mut parameters = std::mem::take(arguments).into_vec();
    let body = parameters.pop()?;
    Some(Ast::Lambda(Rc::new(LambdaDefinition {
        parameters: parameters.into(),
        body,
    })))
}

/// Numbers the parameter uses in a LET's arguments; each binding hides a
/// parameter of its name from the bindings after it and the result.
fn resolve_let(arguments: &mut [Ast], scopes: &mut Vec<Scope>) {
    let outer = scopes.len();
    scopes.push(Scope {
        names: Vec::new(),
        is_lambda: false,
    });
    let last = arguments.len().saturating_sub(1);
    for pair in arguments[..last].chunks_mut(2) {
        if let [declaration, expression] = pair {
            resolve_in(expression, scopes);
            let bound = if let Ast::Name(name) | Ast::LetName { name, .. } = declaration {
                Some(name.clone())
            } else {
                None
            };
            if let (Some(local), Some(scope)) = (bound, scopes.last_mut()) {
                scope.names.push(local);
            }
        }
    }
    if let Some(result) = arguments.last_mut() {
        resolve_in(result, scopes);
    }
    scopes.truncate(outer);
}

/// Whether `parameters` can declare a LAMBDA: names without a period, none
/// repeated, at most [`PARAMETER_LIMIT`].
pub(super) fn valid_parameters(parameters: &[Ast]) -> bool {
    parameters.len() <= PARAMETER_LIMIT
        && parameters.iter().enumerate().all(|(index, parameter)| {
            let Ast::Name(name) = parameter else {
                return false;
            };
            !name.contains('.')
                && !parameters[..index].iter().any(
                    |earlier| matches!(earlier, Ast::Name(other) if other.eq_ignore_ascii_case(name)),
                )
        })
}
