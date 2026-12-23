//! Asks for the engine code that a formula needs, before anything calculates it.

use super::functions::module_of;
use crate::calc::{parse, Ast};
use crate::families::is_resident;

/// Asks for the code of every function in `formula` without calculating it: a
/// rule that first gets its code when it checks an entry lets that entry pass.
pub fn request_code_of(formula: &str) {
    if let Ok(ast) = parse(formula) {
        request_code_in(&ast);
    }
}

fn request_code_in(ast: &Ast) {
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
