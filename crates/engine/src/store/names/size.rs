//! How large a name's formula is to read, so that one too large is refused.

use std::rc::Rc;

use crate::calc::{ArrayLiteral, Ast, NameUse};
use crate::sheet_handle::SheetHandle;
use crate::types::{FormulaError, Value};

use super::order::FormulaPosition;
use super::{DefinedName, NameTable, EXPANSION_NODE_LIMIT};

/// Works out the size of the formulas at `positions`, each after the formulas
/// it uses. One past [`EXPANSION_NODE_LIMIT`] becomes `#NUM!`.
pub(super) fn measure(table: &mut NameTable, positions: &[FormulaPosition]) {
    for &at in positions {
        let (scope, definition) = &table.entries()[at.0].definitions[at.1];
        let DefinedName::Formula(formula) = definition else {
            continue;
        };
        let nodes = read_size(table, &formula.expression, *scope);
        let Some(formula) = table.formula_at_position(at) else {
            continue;
        };

        formula.nodes = nodes;
        if nodes > EXPANSION_NODE_LIMIT {
            formula.expression = Ast::Array(Box::new(ArrayLiteral {
                columns: 1,
                values: Rc::from([Value::Error(FormulaError::Num)]),
            }));
        }
    }
}

/// The nodes a read of `ast` walks, counting each name in it at its own size,
/// saturating. `scope` is the sheet the formula belongs to, or none for the
/// workbook. The names it uses are sized before it; one that uses this formula
/// too counts as one node, as it reads as undefined.
fn read_size(table: &NameTable, ast: &Ast, scope: Option<SheetHandle>) -> usize {
    if let Ast::DefinedName(used, _) = ast {
        return name_size(table, *used, scope);
    }
    let mut size: usize = 1;
    if let Ast::Lambda(definition) = ast {
        size = size.saturating_add(definition.parameters.len());
    }
    ast.any_child(&mut |child| {
        size = size.saturating_add(read_size(table, child, scope));
        false
    });
    size
}

/// The size of the definition that a formula in `scope` reads for `used`. A
/// workbook formula reads the definition of the sheet that uses it, so the
/// largest one counts.
fn name_size(table: &NameTable, used: NameUse, scope: Option<SheetHandle>) -> usize {
    let size_of = |definition: &DefinedName| match definition {
        DefinedName::Formula(formula) => formula.nodes,
        DefinedName::Range(_) => 1,
    };
    let Some((entry, sheet)) = table.entry_on(used, scope.unwrap_or(SheetHandle::NONE)) else {
        return 1;
    };
    if sheet.is_none() {
        let sizes = entry.definitions.iter();
        return sizes.map(|(_, own)| size_of(own)).max().unwrap_or(1);
    }
    NameTable::definition_for(entry, sheet).map_or(1, size_of)
}

/// How deep the nodes of `ast` nest, without the names in it.
pub(super) fn levels(ast: &Ast) -> usize {
    let mut deepest = 0;
    ast.any_child(&mut |child| {
        deepest = deepest.max(levels(child));
        false
    });
    deepest + 1
}
