//! Defined names follow a sheet that gets another name or is removed.

use std::borrow::Cow;

use super::NameEntry;
use crate::calc::{
    invalidate_sheet_refs, rename_sheet_refs, sheet_name_key, sheet_name_needs_quotes,
    write_sheet_name, Ast, NameId,
};
use crate::formula_rewrite::Spelling;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

impl CellStore {
    /// Follow the rename of the sheet `handle` from `old_name` to `name` in
    /// every named formula: its references, and the names it qualifies by
    /// that sheet (`Sheet2!Rate`), which a definition keeps unbound.
    pub(in crate::store) fn rename_sheet_in_named_formulas(
        &mut self,
        handle: SheetHandle,
        old_name: &str,
        name: &str,
    ) {
        let sheets = &self.sheet_names;
        let formulas = self
            .bindings
            .names
            .entries_mut()
            .iter_mut()
            .flat_map(NameEntry::formulas_mut);
        for formula in formulas {
            let renamed = formula.rewrite(sheets, |ast| {
                rename_sheet_refs(ast, handle, name) | rename_qualified_names(ast, old_name, name)
            });
            if renamed && sheet_name_key(old_name) == sheet_name_key(name) {
                formula.source = formula.source_of(&formula.ast, sheets, Spelling::Current);
            }
        }
    }

    /// Binds the names that wait for the sheet `name`, which the workbook has
    /// now, as in `=Sheet2!Rate`. Whether there were any.
    pub(in crate::store) fn bind_names_awaiting_sheet(&mut self, name: &str) -> bool {
        let waiting = self.bindings.names.settled().uses_awaiting_sheet(name);
        self.rebind_name_users(&waiting);
        !waiting.is_empty()
    }

    /// Turn a removed sheet's references into `#REF!`, adding the names
    /// whose formula changed to `changed`. The definitions scoped to that
    /// sheet are already removed.
    pub(in crate::store) fn remove_sheet_from_named_formulas(
        &mut self,
        handle: SheetHandle,
        changed: &mut Vec<NameId>,
    ) {
        let sheets = &self.sheet_names;
        for (entry, index) in self.bindings.names.entries_mut().iter_mut().zip(0..) {
            let mut invalidated = false;
            for formula in entry.formulas_mut() {
                invalidated |= formula.rewrite(sheets, |ast| invalidate_sheet_refs(ast, handle));
            }
            if invalidated {
                changed.extend(NameId::at(index));
            }
        }
    }
}

/// The sheet name a qualifier writes, without its quotes: `'5 Day Roll'`
/// is `5 Day Roll`, and `'Bob''s'` is `Bob's`.
pub(super) fn unquoted_sheet_name(qualifier: &str) -> Cow<'_, str> {
    qualifier
        .strip_prefix('\'')
        .and_then(|inner| inner.strip_suffix('\''))
        .map_or(Cow::Borrowed(qualifier), |inner| {
            Cow::Owned(inner.replace("''", "'"))
        })
}

/// Write the names in `ast` qualified by the sheet `old_name` with the
/// sheet's new `name`; whether any changed.
fn rename_qualified_names(ast: &mut Ast, old_name: &str, name: &str) -> bool {
    if let Ast::Name(text) = ast {
        let Some((qualifier, local)) = text.rsplit_once('!') else {
            return false;
        };
        if sheet_name_key(&unquoted_sheet_name(qualifier)) != sheet_name_key(old_name) {
            return false;
        }
        let mut renamed = String::new();
        write_sheet_name(name, sheet_name_needs_quotes(name), &mut renamed);
        renamed.push('!');
        renamed.push_str(local);
        *text = renamed.into_boxed_str();
        return true;
    }
    ast.fold_children_mut(&mut |child| rename_qualified_names(child, old_name, name))
}
