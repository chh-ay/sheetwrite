//! Writes the new name of a table or a column in the formulas of objects, which are text. One
//! that is gone becomes its cells or `#REF!`. The formulas of cells are bound to the table, and
//! follow it by themselves.

use sheetwrite_base::same_name;
use std::collections::{BTreeMap, BTreeSet};

use sheetwrite_document::{
    Document, DocumentChanges, DocumentObject, DocumentRefusal, HeaderText, MadeBy, ObjectChanges,
    ObjectPatch, ObjectScope, ObjectType, RenamedName, Table,
};

use crate::calc::{NameAfter, WrittenTableRef};
use crate::eval::custom::CustomFunctions;
use crate::formula_rewrite::{rename_tables, tables_to_cells};
use crate::sheet_handle::SheetHandle;
use crate::store::names::{marked, RenamedNames};
use crate::store::tabs::Tabs;
use crate::tables::TableSlots;
use crate::types::AbsCellKey;

struct ChangedTable {
    before: String,
    /// `None` when it keeps its name.
    after: Option<String>,
    is_gone: bool,
    /// From the old name to the new one, which is `None` for a column that is gone.
    columns: Vec<(HeaderText, Option<HeaderText>)>,
}

/// `undo` undoes the changes that were just made, and then also this.
pub(super) fn write_new_names(
    document: &mut Document,
    undo: &mut DocumentChanges,
    made_by: MadeBy,
    tabs: &Tabs,
    functions: Option<&CustomFunctions>,
) -> Result<(), DocumentRefusal> {
    let changed = tables_changed_since(document, &undo.objects_before(), made_by);
    let names = RenamedName::among(document.objects(), &undo.objects_before());
    if names.is_empty() {
        let patches = write_names_of(document, undo, &changed)?;
        undo.add_later_patches(patches);
        return Ok(());
    }

    let renamed = RenamedNames::new(&names, tabs, functions);
    let marked = marked(&names);
    let patches = document.change_formulas_by_field(undo, &|scope, formula| {
        let sheet = match scope {
            ObjectScope::Sheet(sheet_id) => tabs.with_id(sheet_id),
            ObjectScope::Workbook => None,
        };
        renamed.rewrite_around(formula, sheet, &marked, |text| {
            with_names_of(text, &changed)
        })
    });
    undo.add_later_patches(patches.map_err(DocumentRefusal::Object)?);
    Ok(())
}

/// After a move that took tables or columns away. `before` has the tables that moving the cells
/// back doesn't restore. Returns what undoes this, for the time before the cells move back: the
/// other references of a formula have followed the move already.
pub(super) fn write_lost_names(
    document: &mut Document,
    before: &ObjectChanges,
    tables: &TableSlots,
    made_by: MadeBy,
) -> Result<Vec<ObjectPatch>, DocumentRefusal> {
    let mut changed = tables_changed_since(document, before, made_by);
    changed.extend(before.iter().filter_map(|(key, object)| match object {
        Some(DocumentObject::Table(old)) if tables.with_id(key.id.as_str()).is_none() => {
            Some(ChangedTable {
                before: old.name.as_str().to_owned(),
                after: None,
                is_gone: true,
                columns: Vec::new(),
            })
        }
        _ => None,
    }));
    write_names_of(document, &DocumentChanges::default(), &changed)
}

fn write_names_of(
    document: &mut Document,
    undo: &DocumentChanges,
    changed: &[ChangedTable],
) -> Result<Vec<ObjectPatch>, DocumentRefusal> {
    if changed.is_empty() {
        return Ok(Vec::new());
    }

    let patches =
        document.change_formulas_by_field(undo, &|_, formula| with_names_of(formula, changed));
    patches.map_err(DocumentRefusal::Object)
}

fn with_names_of(formula: &str, changed: &[ChangedTable]) -> String {
    if changed.is_empty() {
        return formula.to_owned();
    }

    let table_named = |name: &str| changed.iter().find(|table| same_name(&table.before, name));
    rename_tables(
        formula,
        &|name| {
            let table = table_named(name)?;
            if table.is_gone {
                return Some(NameAfter::Gone);
            }
            table.after.as_deref().map(NameAfter::Called)
        },
        &|owner, column| {
            let mut names = table_named(owner)?.columns.iter();
            let (_, new) = names.find(|(old, _)| same_name(old.as_str(), column))?;
            let called = new.as_ref().map(|name| NameAfter::Called(name.as_str()));
            Some(called.unwrap_or(NameAfter::Gone))
        },
    )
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
        .change_formulas_by_field(undo, &|_, formula| {
            tables_to_cells(formula, &gone, &bind, sheet_names)
        })
        .map_err(DocumentRefusal::Object)?;

    undo.add_later_patches(patches);
    Ok(())
}

/// Those that are still there, with other names or fewer columns.
fn tables_changed_since(
    document: &Document,
    before: &ObjectChanges,
    made_by: MadeBy,
) -> Vec<ChangedTable> {
    let mut changed = Vec::new();
    for (key, object) in before.iter() {
        let now = document.objects().object(key);
        if let (Some(DocumentObject::Table(old)), Some(DocumentObject::Table(new))) = (object, now)
        {
            let columns = changed_columns(old, new, made_by);
            if old.name != new.name || !columns.is_empty() {
                changed.push(ChangedTable {
                    before: old.name.as_str().to_owned(),
                    after: (old.name != new.name).then(|| new.name.as_str().to_owned()),
                    is_gone: false,
                    columns,
                });
            }
        }
    }

    changed
}

fn changed_columns(
    old: &Table,
    new: &Table,
    made_by: MadeBy,
) -> Vec<(HeaderText, Option<HeaderText>)> {
    if old.columns == new.columns {
        return Vec::new();
    }

    let new_columns = new.columns.as_slice().iter();
    let new_names: BTreeMap<_, _> = new_columns
        .map(|column| (&column.id, &column.name))
        .collect();

    let old_columns = old.columns.as_slice();
    let old_ids: BTreeSet<_> = old_columns.iter().map(|column| &column.id).collect();
    // An undo puts a column in the place of the one that its move has just made there. Both
    // can have the same name, and then a text reads the right one. In an edit, it would read a
    // column that only has the name of the lost one.
    let can_replace = match made_by {
        MadeBy::Undo | MadeBy::TakingBack => true,
        MadeBy::ThisPerson | MadeBy::Peer => false,
    };
    let is_replaced = |name: &HeaderText| {
        let mut arrived = new_names.iter().filter(|(id, _)| !old_ids.contains(*id));
        can_replace && arrived.any(|(_, other)| same_name(other.as_str(), name.as_str()))
    };

    let columns = old_columns.iter();
    columns
        .filter_map(|column| match new_names.get(&column.id) {
            Some(now) => {
                (**now != column.name).then(|| (column.name.clone(), Some((*now).clone())))
            }
            None => (!is_replaced(&column.name)).then(|| (column.name.clone(), None)),
        })
        .collect()
}
