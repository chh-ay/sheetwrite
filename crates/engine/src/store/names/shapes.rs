//! Each use of a name records in its node whether the name evaluates to an array
//! ([`Ast::DefinedName`]), so a shape check needs no name table: [`mark`] sets it where a formula's
//! flags are worked out, and [`CellStore::mark_definition_shapes`] in each name's own formula
//! whenever the names are bound. A workbook formula that uses a name some sheet defines in its own
//! scope can have another shape there, so it is read in a copy marked for the reading sheet
//! ([`read_in_copy`], [`mark_copy`]).

use super::order::FormulaPosition;
use super::{Definition, NameFacts, NameScope, SheetFacts};
use crate::calc::{Ast, Func, NameId, NameUse};
use crate::eval::{ast_calls_subtotal, ast_produces_array, Shapes};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{ast_with_names_contains_spill_ref, ast_with_names_is_volatile};

/// As `names` reads it for the formula being bound: its sheet, and the cell
/// `current_formula_origin` gives.
pub(crate) fn mark(ast: &mut Ast, names: NameScope<'_>) {
    mark_uses(ast, names);
}

/// The shapes of the names in it depend on the reading sheet.
pub(super) const fn read_in_copy(formula: &Definition) -> bool {
    formula.sheet_shapes()
}

/// `tree` is a copy of `formula` placed for a cell. The caller's guard is up, so a use of the name
/// inside its own formula reads as undefined.
pub(super) fn mark_copy(tree: &mut Ast, formula: &Definition, names: NameScope<'_>) {
    if formula.sheet_shapes() {
        mark_uses(tree, names);
    }
}

impl CellStore {
    /// Works out each formula's [`NameFacts`] too, and finds the workbook formulas whose shapes
    /// depend on the reading sheet ([`Definition::sheet_shapes`]). `positions` lists each formula
    /// after the names it uses, so one round is enough unless names use each other; the marking
    /// then repeats until nothing changes, at most once more than there are formulas. While a
    /// formula is marked, it reads itself as empty, as a name met in its own formula reads as
    /// undefined.
    pub(super) fn mark_definition_shapes(&mut self, positions: &[FormulaPosition]) {
        let entries = self.bindings.names.entries();
        let mut scoped_sheets = Vec::new();
        for (scope, _) in entries.iter().flat_map(|entry| &entry.definitions) {
            if let Some(own) = scope.filter(|own| !scoped_sheets.contains(own)) {
                scoped_sheets.push(own);
            }
        }
        let scope_at = |&(entry, index): &FormulaPosition| entries[entry].definitions[index].0;
        let definitions: Vec<_> = positions
            .iter()
            .map(|at| (*at, scope_at(at).unwrap_or(SheetHandle::NONE)))
            .collect();
        for &(at, _) in &definitions {
            let Some(formula) = self.bindings.names.formula_at_position(at) else {
                continue;
            };
            formula.facts = NameFacts::default();
            if let Some(by_sheet) = &mut formula.sheet_shapes {
                **by_sheet = SheetFacts::default();
            }
        }
        for _ in 0..=definitions.len() {
            let mut changed = false;
            for &(at, sheet) in &definitions {
                changed |= self.mark_definition(at, sheet, &scoped_sheets);
            }
            if !changed {
                return;
            }
        }
    }

    /// One step of [`Self::mark_definition_shapes`]. Returns whether anything changed.
    fn mark_definition(
        &mut self,
        at: FormulaPosition,
        sheet: SheetHandle,
        scoped_sheets: &[SheetHandle],
    ) -> bool {
        let Some(formula) = self.bindings.names.formula_at_position(at) else {
            return false;
        };
        let mut expression = std::mem::replace(&mut formula.expression, Ast::Missing);
        let names = NameScope::new(&self.bindings, sheet);
        let mut changed = mark_uses(&mut expression, names);
        let sheet_shapes = sheet.is_none() && uses_sheet_shaped_name(&expression, names.table());
        if let Some(formula) = self.bindings.names.formula_at_position(at) {
            changed |= formula.sheet_shapes() != sheet_shapes;
            if !sheet_shapes {
                formula.sheet_shapes = None;
            } else if formula.sheet_shapes.is_none() {
                formula.sheet_shapes = Some(Box::default());
            } else {
                // The per-sheet facts already have their storage.
            }
            formula.expression = expression;
        }
        let Some(id) = NameId::at(at.0) else {
            return changed;
        };
        let facts = name_facts(id, NameScope::new(&self.bindings, sheet));
        let by_sheet = sheet_shapes.then(|| self.sheet_facts(id, scoped_sheets));
        if let Some(formula) = self.bindings.names.formula_at_position(at) {
            changed |= formula.facts != facts;
            formula.facts = facts;
            if let (Some(own), Some(worked_out)) = (&mut formula.sheet_shapes, by_sheet) {
                changed |= **own != worked_out;
                **own = worked_out;
            }
        }
        changed
    }

    /// Only those that read it, not a definition of their own.
    fn sheet_facts(&self, id: NameId, sheets: &[SheetHandle]) -> SheetFacts {
        let Some(entry) = self.bindings.names.entry(id) else {
            return SheetFacts::default();
        };
        SheetFacts(
            sheets
                .iter()
                .filter(|&&sheet| {
                    entry
                        .definitions
                        .iter()
                        .all(|(scope, _)| *scope != Some(sheet))
                })
                .map(|&sheet| (sheet, name_facts(id, NameScope::new(&self.bindings, sheet))))
                .collect(),
        )
    }
}

fn mark_uses(ast: &mut Ast, names: NameScope<'_>) -> bool {
    if let Ast::DefinedName(used, produces_array) = ast {
        let marked = names.facts(*used).has(NameFacts::ARRAY);
        let changed = *produces_array != marked;
        *produces_array = marked;
        return changed;
    }
    ast.fold_children_mut(&mut |child| mark_uses(child, names))
}

/// As a formula that uses it reads it.
fn name_facts(id: NameId, names: NameScope<'_>) -> NameFacts {
    let read = names.read(NameUse::unqualified(id));
    if let Some(range) = read.range() {
        return NameFacts::default().with(
            NameFacts::ARRAY,
            range.row_start != range.row_end || range.col_start != range.col_end,
        );
    }
    let Some(expression) = read.formula() else {
        return NameFacts::default();
    };
    let facts = NameFacts::default()
        .with(
            NameFacts::ARRAY,
            ast_produces_array(expression, Shapes::top(names)),
        )
        .with(
            NameFacts::VOLATILE,
            ast_with_names_is_volatile(expression, names),
        )
        .with(
            NameFacts::SPILL_REFS,
            ast_with_names_contains_spill_ref(expression, names),
        )
        .with(
            NameFacts::CALLS_SUBTOTAL,
            ast_calls_subtotal(expression, names),
        )
        .with(NameFacts::UNION, is_union(expression, names));
    with_pivot_data_fact(facts, expression, names)
}

/// Written, or through the name it stands for.
fn is_union(expression: &Ast, names: NameScope<'_>) -> bool {
    if let Ast::DefinedName(used, _) = expression {
        return names.facts(*used).has(NameFacts::UNION);
    }
    matches!(expression, Ast::Func(Func::Union, ..))
}

fn with_pivot_data_fact(facts: NameFacts, expression: &Ast, names: NameScope<'_>) -> NameFacts {
    facts.with(
        NameFacts::CALLS_PIVOT_DATA,
        crate::eval::analysis::ast_calls_pivot_data(expression, names),
    )
}

/// One that some sheet defines in its own scope, or whose workbook formula has
/// [`Definition::sheet_shapes`].
fn uses_sheet_shaped_name(ast: &Ast, table: &super::NameTable) -> bool {
    if let Ast::DefinedName(used, _) = ast {
        // A sheet that qualifies the name is the same for every reader.
        let entry = table.entry(used.name).filter(|_| used.sheet.is_none());
        return entry.is_some_and(|named| {
            named
                .definitions
                .iter()
                .any(|(scope, definition)| match definition {
                    super::DefinedName::Range(_) => scope.is_some(),
                    super::DefinedName::Formula(formula) => {
                        scope.is_some() || formula.sheet_shapes()
                    }
                })
        });
    }
    ast.any_child(&mut |child| uses_sheet_shaped_name(child, table))
}
