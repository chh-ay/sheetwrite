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

/// The cells of a table reference after an edit of its table; `None` when
/// the reference no longer reads anything.
pub(crate) type TableRefresh<'a> = dyn Fn(&StructuredRef) -> Option<StructuredRef> + 'a;

/// Refresh each reference to table slot `table` with `refresh`; a reference
/// it drops becomes `#REF!`. Returns whether the tree names the table.
pub(crate) fn refresh_table_refs(ast: &mut Ast, table: u16, refresh: &TableRefresh<'_>) -> bool {
    if let Ast::Structured(reference) = ast {
        if reference.table != table {
            return false;
        }
        *ast = refresh(reference).map_or(Ast::InvalidRef, Ast::Structured);
        return true;
    }
    ast.fold_children_mut(&mut |child| refresh_table_refs(child, table, refresh))
}

/// The new name of a renamed column, `None` for a column that keeps its name.
type ColumnRename<'a, 't> = dyn Fn(&str) -> Option<&'t str> + 'a;

/// Follow the rename of the table `old` to `name` in the references that no
/// table binds, as a defined name's formula keeps them, and of its columns.
/// Returns whether any reference changed.
pub(crate) fn rename_table_refs(
    ast: &mut Ast,
    (old, name): (&str, &str),
    column: &ColumnRename<'_, '_>,
) -> bool {
    let Ast::UnresolvedStructured(reference) = ast else {
        return ast.fold_children_mut(&mut |child| rename_table_refs(child, (old, name), column));
    };
    let reads_table = reference
        .table
        .as_deref()
        .is_some_and(|table| same_name(table, old));
    if !reads_table {
        return false;
    }
    let current_names = reference.brackets.columns.as_ref().try_map(|written| {
        let current = column(written).unwrap_or(written);
        Some(Cow::Owned(current.to_owned()))
    });
    let Some(columns) = current_names else {
        return false;
    };
    let renamed = WrittenTableRef {
        table: Some(Cow::Owned(name.to_owned())),
        brackets: TableBrackets {
            rows: reference.brackets.rows,
            columns,
        },
    };
    let is_changed = renamed != **reference;
    **reference = renamed;
    is_changed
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

/// Makes the references to the sheets `gone` wait for a sheet with that name
/// again. Only the sheets of linked workbooks go this way; the text stays the same.
pub(crate) fn unlink_sheet_refs(ast: &mut Ast, gone: &[SheetHandle], names: &[String]) -> bool {
    let (sheet, quoted, target) = match *ast {
        Ast::AbsCell(sheet, row, column, flags) => {
            (sheet, flags.quoted(), Ast::Cell(row, column, flags))
        }
        Ast::AbsRange(sheet, r0, c0, r1, c1, flags) => {
            let target = Ast::Range(r0, c0, r1, c1, flags);
            (sheet, flags.start.quoted(), target)
        }
        _ => {
            return ast.fold_children_mut(&mut |child| unlink_sheet_refs(child, gone, names));
        }
    };
    if !gone.contains(&sheet.handle) {
        return false;
    }

    *ast = Ast::Detached(Box::new(DetachedRef {
        sheet: UnresolvedSheetRef {
            name: names[sheet.handle].clone(),
            quoted,
        },
        target,
    }));
    true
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
