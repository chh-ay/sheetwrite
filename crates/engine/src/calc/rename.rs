//! Rewriting references when sheets or tables are renamed, moved or removed.

use super::*;

/// Update the quote flag of each reference to the sheet with `handle` after
/// that sheet is renamed to `name`. A bound reference or name holds the handle,
/// not the sheet's name, so only its quoting changes. Returns whether `ast` uses
/// the sheet, so its text has to be written again.
pub(crate) fn rename_sheet_refs(ast: &mut Ast, handle: SheetHandle, name: &str) -> bool {
    match ast {
        Ast::AbsCell(sheet, _, _, flags) if sheet.handle == handle => {
            *flags = flags.with_quoted(sheet_name_needs_quotes(name));
            true
        }
        Ast::AbsRange(sheet, _, _, _, _, flags) if sheet.handle == handle => {
            flags.start = flags.start.with_quoted(sheet_name_needs_quotes(name));
            true
        }
        Ast::DefinedName(used, _) if used.sheet == handle => true,
        Ast::SheetSpan(span) => {
            let mut changed = false;
            for endpoint in [&mut span.first, &mut span.last] {
                if endpoint.handle == handle {
                    endpoint.quoted = sheet_name_needs_quotes(name);
                    changed = true;
                }
            }
            changed
        }
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Name(_)
        | Ast::DefinedName(..)
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::Cell(..)
        | Ast::Detached(_)
        | Ast::AbsCell(..)
        | Ast::Range(..)
        | Ast::AbsRange(..)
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
        | Ast::LetName { .. }
        | Ast::Array { .. } => {
            ast.fold_children_mut(&mut |child| rename_sheet_refs(child, handle, name))
        }
        Ast::Parameter { .. } | Ast::Lambda(_) | Ast::RegexPattern(_) => {
            ast.fold_children_mut(&mut |child| rename_sheet_refs(child, handle, name))
        }
    }
}

/// What stands for a table reference after an edit of its table.
pub(crate) type TableRefresh<'a> = dyn Fn(&StructuredRef) -> Ast + 'a;

/// Refresh each reference to table slot `table` with `refresh`. Returns whether
/// the tree names the table.
pub(crate) fn refresh_table_refs(ast: &mut Ast, table: u16, refresh: &TableRefresh<'_>) -> bool {
    if let Ast::Structured(reference) = ast {
        if reference.table != table {
            return false;
        }
        *ast = refresh(reference);
        return true;
    }
    ast.fold_children_mut(&mut |child| refresh_table_refs(child, table, refresh))
}

/// What became of a table or a column that a formula names.
#[derive(Clone, Copy)]
pub(crate) enum NameAfter<'n> {
    Called(&'n str),
    /// Every reference with it is `#REF!`.
    Gone,
}

/// Asked with the old name of a table. `None` when it stays.
pub(crate) type NewTableName<'f, 'n> = dyn Fn(&str) -> Option<NameAfter<'n>> + 'f;

/// Asked with the old names of a table, which is empty for brackets without one, and of a
/// column. `None` when it stays.
pub(crate) type NewColumnName<'f, 'n> = dyn Fn(&str, &str) -> Option<NameAfter<'n>> + 'f;

/// All tables and columns get their new names at once, so two can trade theirs. For a tree
/// whose table references no table binds. Returns whether it changed.
pub(crate) fn rename_tables_in(
    ast: &mut Ast,
    new_table: &NewTableName<'_, '_>,
    new_column: &NewColumnName<'_, '_>,
) -> bool {
    let mut is_changed = rename_table_refs(ast, new_table, new_column);

    // A table's name alone reads as any other name, which LET or LAMBDA can declare.
    let written = std::mem::replace(ast, Ast::Missing);
    *ast = bind_defined_names(written, &mut |used| {
        if used.is_called || used.on_sheet.is_some() {
            return None;
        }
        let after = new_table(used.name)?;
        is_changed = true;
        Some(match after {
            NameAfter::Called(name) => {
                let whole = WrittenTableRef::whole(Cow::Borrowed(name));
                Ast::UnresolvedStructured(Box::new(whole.into_owned()))
            }
            NameAfter::Gone => Ast::InvalidRef,
        })
    });

    is_changed
}

fn rename_table_refs(
    ast: &mut Ast,
    new_table: &NewTableName<'_, '_>,
    new_column: &NewColumnName<'_, '_>,
) -> bool {
    let Ast::UnresolvedStructured(reference) = ast else {
        return ast.fold_children_mut(&mut |child| rename_table_refs(child, new_table, new_column));
    };
    let Some(renamed) = renamed_table_ref(reference, new_table, new_column) else {
        *ast = Ast::InvalidRef;
        return true;
    };
    let is_changed = renamed != **reference;
    **reference = renamed;
    is_changed
}

/// `None` when the table or a column of it is gone.
fn renamed_table_ref(
    reference: &WrittenTableRef<'_>,
    new_table: &NewTableName<'_, '_>,
    new_column: &NewColumnName<'_, '_>,
) -> Option<WrittenTableRef<'static>> {
    let current = |written: &str, after: Option<NameAfter<'_>>| match after {
        Some(NameAfter::Called(name)) => Some(Cow::Owned(name.to_owned())),
        Some(NameAfter::Gone) => None,
        None => Some(Cow::Owned(written.to_owned())),
    };

    let owner = reference.table.as_deref().unwrap_or("");
    let written_columns = reference.brackets.columns.as_ref();
    let columns = written_columns.try_map(|name| current(name, new_column(owner, name)))?;
    let table = match reference.table.as_deref() {
        Some(name) => Some(current(name, new_table(name))?),
        None => None,
    };
    Some(WrittenTableRef {
        table,
        brackets: TableBrackets {
            rows: reference.brackets.rows,
            columns,
        },
    })
}

type TableRefVisit<'a> = dyn FnMut(Option<&StructuredRef>) + 'a;

/// Visit each table reference of `ast`, `None` for one that no table binds.
pub(crate) fn for_each_table_ref(ast: &Ast, visit: &mut TableRefVisit<'_>) {
    if let Ast::Structured(reference) = ast {
        visit(Some(reference));
    } else if let Ast::UnresolvedStructured(_) = ast {
        visit(None);
    } else {
        ast.any_child(&mut |child| {
            for_each_table_ref(child, visit);
            false
        });
    }
}

/// Point the references whose sheet name has the lookup `key` at `handle`,
/// or back to unresolved sheet references when `handle` is `None`. Only the
/// sheets of linked workbooks come and go this way; the text stays the same.
pub(crate) fn relink_sheet_refs(
    ast: &mut Ast,
    key: &SheetNameKey,
    handle: Option<SheetHandle>,
    names: &[String],
) -> bool {
    let relinked = match (&*ast, handle) {
        (Ast::Detached(reference), Some(linked))
            if sheet_name_key(&reference.sheet.name) == *key =>
        {
            bound_target(reference, linked)
        }
        (Ast::AbsCell(sheet, row, column, flags), None)
            if names
                .get(sheet.handle.index())
                .is_some_and(|name| sheet_name_key(name) == *key) =>
        {
            Some(Ast::Detached(Box::new(DetachedRef {
                sheet: UnresolvedSheetRef {
                    name: names[sheet.handle].clone(),
                    quoted: flags.quoted(),
                },
                target: Ast::Cell(*row, *column, *flags),
            })))
        }
        (Ast::AbsRange(sheet, r0, c0, r1, c1, flags), None)
            if names
                .get(sheet.handle.index())
                .is_some_and(|name| sheet_name_key(name) == *key) =>
        {
            Some(Ast::Detached(Box::new(DetachedRef {
                sheet: UnresolvedSheetRef {
                    name: names[sheet.handle].clone(),
                    quoted: flags.start.quoted(),
                },
                target: Ast::Range(*r0, *c0, *r1, *c1, *flags),
            })))
        }
        _ => None,
    };
    if let Some(replacement) = relinked {
        *ast = replacement;
        true
    } else {
        ast.fold_children_mut(&mut |child| relink_sheet_refs(child, key, handle, names))
    }
}

/// Replace every cell, range, name and table reference to the removed sheet
/// with `handle` with `#REF!`. Returns whether any reference changed. 3-D
/// references are left to [`refresh_sheet_spans`]: removing one of their
/// sheets shrinks the span instead.
pub(crate) fn invalidate_sheet_refs(ast: &mut Ast, handle: SheetHandle) -> bool {
    let invalid = matches!(
        ast,
        Ast::AbsCell(sheet, ..) | Ast::AbsRange(sheet, ..) if sheet.handle == handle
    ) || matches!(ast, Ast::Structured(reference) if reference.sheet == handle)
        || matches!(ast, Ast::DefinedName(used, _) if used.sheet == handle);
    if invalid {
        *ast = Ast::InvalidRef;
        return true;
    }

    ast.fold_children_mut(&mut |child| invalidate_sheet_refs(child, handle))
}
