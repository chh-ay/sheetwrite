//! How many nodes a read of a defined name walks, with every name it uses
//! counted at its own size, so a definition too large to expand is refused.

use crate::calc::{Ast, NameId};
use crate::sheet_handle::SheetHandle;
use crate::types::FORMULA_RECURSION_LIMIT;

use super::{DefinedName, NameTable};

/// The nodes a read of the definition `(scope, id)` walks, counting each name
/// in it at its own size, saturating, and kept in the definition. A name
/// met again inside its own formula counts as one node, as it reads as
/// undefined.
pub(super) fn definition_size(
    table: &NameTable,
    (scope, id): (Option<SheetHandle>, NameId),
    depth: usize,
) -> usize {
    let Some(DefinedName::Formula(formula)) = table.defined_at(scope, id) else {
        return 1;
    };
    if let Some(size) = formula.nodes.get() {
        return size;
    }
    // A cycle reads as undefined where it closes.
    formula.nodes.set(Some(1));
    let size = if depth > FORMULA_RECURSION_LIMIT {
        usize::MAX
    } else {
        expression_size(table, &formula.expression, scope, depth)
    };
    formula.nodes.set(Some(size));
    size
}

/// The nodes of `ast`, counting each name in it at the size of its
/// definition in `scope`, else the workbook's.
fn expression_size(
    table: &NameTable,
    ast: &Ast,
    scope: Option<SheetHandle>,
    depth: usize,
) -> usize {
    if let Ast::DefinedName(id, _) = ast {
        let own = scope.filter(|_| table.defined_at(scope, *id).is_some());
        return definition_size(table, (own, *id), depth + 1);
    }
    let mut size: usize = 1;
    #[cfg(feature = "analysis")]
    if let Ast::Lambda(definition) = ast {
        size = size.saturating_add(definition.parameters.len());
    }
    ast.any_child(&mut |child| {
        size = size.saturating_add(expression_size(table, child, scope, depth));
        false
    });
    size
}
