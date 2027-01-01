//! Writes the new name of a table or a column in the formulas of objects, which are text, or
//! its cells when it is gone. Those of cells are bound to the table, and follow it by
//! themselves.

use sheetwrite_base::same_name;
use std::collections::BTreeMap;

use sheetwrite_document::{
    Document, DocumentChanges, DocumentObject, DocumentRefusal, HeaderText, ObjectChanges,
    ObjectType, Table,
};

use crate::calc::WrittenTableRef;
use crate::formula_rewrite::{rename_tables, tables_to_cells};
use crate::sheet_handle::SheetHandle;
use crate::tables::TableSlots;
use crate::types::AbsCellKey;

struct RenamedTable {
    before: String,
    /// `None` when only columns have new names.
    after: Option<String>,
    /// From the old name to the new one.
    columns: Vec<(HeaderText, HeaderText)>,
}

/// `undo` undoes the changes that were just made, and then also this.
pub(super) fn write_new_names(
    document: &mut Document,
    undo: &mut DocumentChanges,
) -> Result<(), DocumentRefusal> {
    let renamed = tables_renamed_since(document, &undo.objects_before());
    if renamed.is_empty() {
        return Ok(());
    }

    let table_named = |name: &str| renamed.iter().find(|table| same_name(&table.before, name));
    let patches = document
        .change_formulas_by_field(undo, &|formula| {
            rename_tables(
                formula,
                &|name| table_named(name)?.after.as_deref(),
                &|owner, column| {
                    let columns = table_named(owner)?.columns.iter();
                    let mut names = columns.filter(|(old, _)| same_name(old.as_str(), column));
                    names.next().map(|(_, new)| new.as_str())
                },
            )
        })
        .map_err(DocumentRefusal::Object)?;

    undo.add_later_patches(patches);
    Ok(())
}

/// As [`write_new_names`]. `tables` still has those that were just removed.
pub(super) fn write_cells_of_tables(
    document: &mut Document,
    undo: &mut DocumentChanges,
    tables: &TableSlots,
    sheet_names: &[String],
) -> Result<(), DocumentRefusal> {
    let gone: Vec<_> = undo
        .objects_before()
        .iter()
        .filter(|(key, _)| key.object_type == ObjectType::Table)
        .filter(|(key, _)| document.objects().object(key).is_none())
        .filter_map(|(key, _)| Some(tables.with_id(key.id.as_str())?.0))
        .collect();
    if gone.is_empty() {
        return Ok(());
    }

    // An object has no cell in the row of a table.
    let nowhere = AbsCellKey {
        sheet: SheetHandle::NONE,
        row: 0,
        column: 0,
    };
    let bind = |written: &WrittenTableRef<'_>| tables.bind(written, nowhere);
    let patches = document
        .change_formulas_by_field(undo, &|formula| {
            tables_to_cells(formula, &gone, &bind, sheet_names)
        })
        .map_err(DocumentRefusal::Object)?;

    undo.add_later_patches(patches);
    Ok(())
}

fn tables_renamed_since(document: &Document, before: &ObjectChanges) -> Vec<RenamedTable> {
    let mut renamed = Vec::new();
    for (key, object) in before.iter() {
        let now = document.objects().object(key);
        if let (Some(DocumentObject::Table(old)), Some(DocumentObject::Table(new))) = (object, now)
        {
            let columns = renamed_columns(old, new);
            if old.name != new.name || !columns.is_empty() {
                renamed.push(RenamedTable {
                    before: old.name.as_str().to_owned(),
                    after: (old.name != new.name).then(|| new.name.as_str().to_owned()),
                    columns,
                });
            }
        }
    }

    renamed
}

fn renamed_columns(old: &Table, new: &Table) -> Vec<(HeaderText, HeaderText)> {
    if old.columns == new.columns {
        return Vec::new();
    }

    let old_columns = old.columns.as_slice().iter();
    let old_names: BTreeMap<_, _> = old_columns
        .map(|column| (&column.id, &column.name))
        .collect();

    let columns = new.columns.as_slice().iter();
    columns
        .filter_map(|column| {
            let before = *old_names.get(&column.id)?;
            (*before != column.name).then(|| (before.clone(), column.name.clone()))
        })
        .collect()
}
