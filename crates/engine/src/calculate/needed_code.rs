use super::array::node_shape;
use super::functions::module_of;
use crate::formula::parse;
use crate::formula::Ast;
use crate::formula::Func;
use crate::formula::Shape;
use crate::host::families::is_resident;
use crate::host::families::Module;

/// Asks for the code of every function in `formula` without calculating it: a
/// rule that first gets its code when it checks an entry lets that entry pass.
pub fn request_code_of(formula: &str) {
    if let Ok(ast) = parse(formula) {
        request_code_in(&ast);
    }
}

fn request_code_in(ast: &Ast) {
    if let Ast::Func(func, ..) = ast {
        // One condition or value needs no other module, an array of them does.
        let is_branch = matches!(
            func,
            Func::If | Func::IfError | Func::IfNa | Func::Ifs | Func::Switch | Func::Choose
        );
        if is_branch && node_shape(ast) != Shape::Scalar {
            is_resident(Module::Array);
        }
        if let Some(module) = module_of(*func) {
            is_resident(module);
        }
    }

    ast.any_child(&mut |child| {
        request_code_in(child);
        false
    });
}
