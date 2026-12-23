//! Asks for the engine code that a formula needs, before anything calculates it.

use super::array::node_shape;
use super::functions::module_of;
use crate::calc::{parse, Ast, Shape};
use crate::families::{is_resident, Module};

/// Asks for the code of every function in `formula` without calculating it: a
/// rule that first gets its code when it checks an entry lets that entry pass.
pub fn request_code_of(formula: &str) {
    if let Ok(ast) = parse(formula) {
        request_code_in(&ast);
    }
}

fn request_code_in(ast: &Ast) {
    // Reading a range needs no code of its own; calculating with one does.
    let is_range = matches!(ast, Ast::Range(..) | Ast::AbsRange(..));
    if !is_range && node_shape(ast) != Shape::Scalar {
        is_resident(Module::Array);
    }
    if let Ast::Func(func, ..) = ast {
        if let Some(module) = module_of(*func) {
            is_resident(module);
        }
    }

    ast.any_child(&mut |child| {
        request_code_in(child);
        false
    });
}
