//! Formulas are saved as texts, and others can rename a table while an undo waits. Then the
//! formulas that it gives back need the names of now.

use sheetwrite_base::{Area, CellPos};

use super::undo::UndoPart;
use crate::cell_block::builder::BlockError;
use crate::column_id::ColumnId;
use crate::ids::{ObjectId, ObjectScope, SheetId};
use crate::object::shared::SharedObject;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::Objects;

/// The tables of a workbook at one moment.
#[derive(Clone, Debug, Default)]
pub struct SavedTables(Vec<(SheetId, SharedObject)>);

/// The tables on both sides of an edit. Only what is called differently than right after it
/// was renamed by others: what the edit itself has renamed gets its old name from the undo.
#[derive(Clone, Debug, Default)]
pub struct TablesAround {
    pub before: SavedTables,
    pub after: SavedTables,
}

/// A table that a formula still calls by its old names.
#[derive(Clone, Debug)]
pub struct NewNames {
    pub sheet_id: SheetId,
    /// A formula in these cells can leave out the table's name.
    pub area: Area,
    pub name: String,
    /// `None` when it's still called `name`.
    pub new_name: Option<NewName>,
    /// Those that have changed, each after its old name.
    pub columns: Vec<(String, NewName)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewName {
    Called(String),
    Gone,
}

/// Writes a formula with new names. Without a cell, it's the formula of an object.
pub(crate) type WriteNewNames<'w> =
    dyn Fn(&str, Option<(&SheetId, CellPos)>, &[NewNames]) -> String + 'w;

#[derive(Clone, Debug)]
pub(super) struct TableNames {
    sheet_id: SheetId,
    id: ObjectId,
    area: Area,
    name: String,
    columns: Vec<(ColumnId, String)>,
}

impl SavedTables {
    #[must_use]
    pub fn of(objects: &Objects) -> Self {
        let tables = objects.shared_of_type(ObjectType::Table);
        let on_sheets = tables.filter_map(|(scope, table)| match scope {
            ObjectScope::Sheet(sheet_id) => Some((sheet_id.clone(), table.clone())),
            ObjectScope::Workbook => None,
        });
        Self(on_sheets.collect())
    }

    pub(super) fn names(&self) -> Vec<TableNames> {
        let tables = self.0.iter().filter_map(|(sheet_id, object)| {
            let DocumentObject::Table(table) = &**object else {
                return None;
            };
            let columns = table.columns.as_slice().iter();
            Some(TableNames {
                sheet_id: sheet_id.clone(),
                id: table.id.clone(),
                area: table.area,
                name: table.name.as_str().to_owned(),
                columns: columns
                    .map(|own| (own.id.clone(), own.name.as_str().to_owned()))
                    .collect(),
            })
        });
        tables.collect()
    }
}

impl TableNames {
    fn column_ids(tables: [Option<&Self>; 2]) -> Vec<&ColumnId> {
        let mut ids = Vec::new();
        for (id, _) in tables.into_iter().flatten().flat_map(|own| &own.columns) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids
    }

    fn column(&self, id: &ColumnId) -> Option<&str> {
        let mut columns = self.columns.iter();
        let (_, name) = columns.find(|(own, _)| own == id)?;
        Some(name)
    }
}

impl TablesAround {
    /// Writes the formulas of an undo with the names of `now`, all at once: two tables can
    /// have traded theirs.
    pub(super) fn write_new_names(
        &self,
        parts: &mut [UndoPart],
        now: &[TableNames],
        write: &WriteNewNames<'_>,
    ) -> Result<(), BlockError> {
        let renamed = self.new_names(now);
        if renamed.is_empty() {
            return Ok(());
        }

        for own in parts {
            own.part
                .respell_formulas(&|formula, cell| write(formula, cell, &renamed))?;
        }
        Ok(())
    }

    fn new_names(&self, now: &[TableNames]) -> Vec<NewNames> {
        let all_after = self.after.names();
        let tables = self.before.names().into_iter().filter_map(|was| {
            let own_after = same_table(&all_after, &was);
            let own_now = same_table(now, &was);
            let name_in = |table: Option<&TableNames>| Some(table?.name.clone());
            let new_name = renamed_by_others(name_in(own_after), name_in(own_now));

            let mut columns = Vec::new();
            for (id, name) in was.columns {
                let name_in = |table: Option<&TableNames>| Some(table?.column(&id)?.to_owned());
                let renamed = renamed_by_others(name_in(own_after), name_in(own_now));
                columns.extend(renamed.map(|new_name| (name, new_name)));
            }

            let is_renamed = new_name.is_some() || !columns.is_empty();
            is_renamed.then(|| NewNames {
                sheet_id: was.sheet_id,
                // Others can have moved it, and the formulas with it.
                area: own_now.map_or(was.area, |table| was.area.around(table.area)),
                name: was.name,
                new_name,
                columns,
            })
        });
        tables.collect()
    }

    /// What is called how once the edit is undone, for the edit before it in the same step.
    pub(super) fn names_once_undone(&self, now: &[TableNames]) -> Vec<TableNames> {
        let (all_before, all_after) = (self.before.names(), self.after.names());
        let added = now
            .iter()
            .filter(|own| same_table(&all_before, own).is_none());

        let tables = all_before.iter().chain(added).filter_map(|own| {
            let lists = [all_before.as_slice(), &all_after, now];
            let states @ [was, own_after, own_now] = lists.map(|tables| same_table(tables, own));
            let table = if own_after.is_some() == own_now.is_some() {
                was
            } else {
                own_now
            }?;
            let names = states.map(|state| Some(state?.name.clone()));

            let ids = TableNames::column_ids([was, own_now]).into_iter();
            let columns = ids.filter_map(|id| {
                let called = states.map(|state| Some(state?.column(id)?.to_owned()));
                Some((id.clone(), once_undone(called)?))
            });
            Some(TableNames {
                name: once_undone(names)?,
                columns: columns.collect(),
                ..table.clone()
            })
        });
        tables.collect()
    }
}

/// A cut can have taken it to another sheet.
fn same_table<'t>(tables: &'t [TableNames], table: &TableNames) -> Option<&'t TableNames> {
    let mut alike = tables.iter().filter(|own| own.id == table.id);
    let first = alike.next();
    let on_its_sheet = |own: &&TableNames| own.sheet_id == table.sheet_id;
    first
        .filter(on_its_sheet)
        .or_else(|| alike.find(on_its_sheet))
        .or(first)
}

fn renamed_by_others(after: Option<String>, now: Option<String>) -> Option<NewName> {
    (after != now).then(|| now.map_or(NewName::Gone, NewName::Called))
}

/// Gets a name before the edit, right after it, and now.
pub(super) fn once_undone<T: PartialEq>([was, after, now]: [Option<T>; 3]) -> Option<T> {
    if after == now {
        was
    } else {
        now
    }
}
