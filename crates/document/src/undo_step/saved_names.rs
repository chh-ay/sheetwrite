//! Formulas are saved as texts, and others can rename a table, a defined name or a sheet while an
//! undo waits. Then the formulas that it gives back need the names of now.

use std::collections::BTreeMap;

use sheetwrite_base::{name_key, Area, NameKey};

use super::sheet_names::{RenamedSheet, SheetNames};
use super::undo::UndoPart;
use crate::cell_block::builder::BlockError;
use crate::column_id::ColumnId;
use crate::document::AllNames;
use crate::formula::FormulaPlace;
use crate::ids::{ObjectId, ObjectScope, SheetId};
use crate::object::change::ObjectChanges;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::{Objects, SavedNames};

/// The names on both sides of an edit. Only what is called differently than right after it was
/// renamed by others: what the edit itself has renamed gets its old name from the undo.
#[derive(Clone, Debug, Default)]
pub struct NamesAround {
    pub before: AllNames,
    pub after: AllNames,
}

/// What others have renamed since an edit.
#[derive(Clone, Debug, Default)]
pub struct RenamedSince {
    pub tables: Vec<NewNames>,
    pub names: Vec<RenamedName>,
    pub sheets: Vec<RenamedSheet>,
}

/// A defined name with another spelling than before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenamedName {
    pub scope: ObjectScope,
    pub old: Spelling,
    pub new: Spelling,
}

/// Which scopes define a name with this spelling before a change, and after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spelling {
    pub name: String,
    pub before: Vec<ObjectScope>,
    pub after: Vec<ObjectScope>,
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

pub(crate) type WriteNewNames<'w> = dyn Fn(&str, FormulaPlace<'_>, &RenamedSince) -> String + 'w;

/// What everything is called when the turn of an edit comes.
pub(super) enum CalledNow {
    Saved(AllNames),
    Listed {
        tables: Vec<TableNames>,
        names: Vec<CalledName>,
        sheets: SheetNames,
    },
}

#[derive(Clone, Debug)]
pub(super) struct CalledName {
    scope: ObjectScope,
    id: ObjectId,
    name: String,
}

#[derive(Clone, Debug)]
pub(super) struct TableNames {
    sheet_id: SheetId,
    id: ObjectId,
    area: Area,
    name: String,
    columns: Vec<(ColumnId, String)>,
}

fn names_of(saved: &SavedNames) -> Vec<CalledName> {
    let names = saved.iter().filter_map(|(scope, object)| {
        let DocumentObject::DefinedName(name) = object else {
            return None;
        };
        Some(CalledName {
            scope: scope.clone(),
            id: name.id.clone(),
            name: name.name.as_str().to_owned(),
        })
    });
    names.collect()
}

fn tables_of(saved: &SavedNames) -> Vec<TableNames> {
    let tables = saved.iter().filter_map(|own| {
        let (ObjectScope::Sheet(sheet_id), DocumentObject::Table(table)) = own else {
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

impl RenamedName {
    /// Those that a change has renamed. `before` has the changed objects as they were.
    #[must_use]
    pub fn among(objects: &Objects, before: &ObjectChanges) -> Vec<Self> {
        let old_names = || {
            before.iter().filter_map(|(key, object)| match object {
                Some(DocumentObject::DefinedName(old)) => Some((key, old.name.as_str())),
                _ => None,
            })
        };
        let spelling = |name: &str, key: &NameKey| {
            let now: Vec<_> = objects.named(&[ObjectType::DefinedName], key).collect();
            let stayed = now.iter().filter(|own| before.get(own).is_none());
            let changed = old_names().filter(|(_, other)| name_key(other) == *key);
            let then = stayed.chain(changed.map(|(own, _)| own));
            Spelling {
                name: name.to_owned(),
                before: then.map(|own| own.scope.clone()).collect(),
                after: now.iter().map(|own| own.scope.clone()).collect(),
            }
        };

        let renamed = old_names().filter_map(|(key, old_name)| {
            let Some(DocumentObject::DefinedName(new)) = objects.object(key) else {
                return None;
            };
            let new_name = new.name.as_str();
            let (old_key, new_key) = (name_key(old_name), name_key(new_name));
            (old_key != new_key).then(|| Self {
                scope: key.scope.clone(),
                old: spelling(old_name, &old_key),
                new: spelling(new_name, &new_key),
            })
        });
        renamed.collect()
    }

    fn between(was: &[CalledName], then: &[CalledName]) -> Vec<Self> {
        let then_by_id = by_id(then);
        let spelling = |name: &str| {
            let key = name_key(name);
            let scopes = |names: &[CalledName]| {
                let alike = names.iter().filter(|own| name_key(&own.name) == key);
                alike.map(|own| own.scope.clone()).collect()
            };
            Spelling {
                name: name.to_owned(),
                before: scopes(was),
                after: scopes(then),
            }
        };

        let renamed = was.iter().filter_map(|old| {
            let new = then_by_id.get(&(&old.scope, &old.id))?;
            (name_key(&old.name) != name_key(&new.name)).then(|| Self {
                scope: old.scope.clone(),
                old: spelling(&old.name),
                new: spelling(&new.name),
            })
        });
        renamed.collect()
    }
}

fn by_id(names: &[CalledName]) -> BTreeMap<(&ObjectScope, &ObjectId), &CalledName> {
    let by_id = names.iter().map(|own| ((&own.scope, &own.id), own));
    by_id.collect()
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

impl RenamedSince {
    const fn is_empty(&self) -> bool {
        self.tables.is_empty() && self.names.is_empty() && self.sheets.is_empty()
    }
}

impl NamesAround {
    /// Writes the formulas of an undo with the names of `now`, all at once: two tables can
    /// have traded theirs. Returns what is called how once the edit is undone, for the edit
    /// before it in the same step.
    pub(super) fn write_new_names(
        &self,
        parts: &mut [UndoPart],
        now: CalledNow,
        write: &WriteNewNames<'_>,
    ) -> Result<CalledNow, BlockError> {
        let (tables, names, sheets) = match now {
            CalledNow::Saved(own) if own.is_same(&self.after) => {
                return Ok(CalledNow::Saved(self.before.clone()));
            }
            CalledNow::Saved(AllNames {
                tables_and_names,
                tabs,
            }) => (
                tables_of(&tables_and_names),
                names_of(&tables_and_names),
                SheetNames::of(&tabs),
            ),
            CalledNow::Listed {
                tables,
                names,
                sheets,
            } => (tables, names, sheets),
        };
        let tabs = [&self.before.tabs, &self.after.tabs];

        let names_then = self.names_once_undone(&names);
        let renamed = RenamedSince {
            tables: self.new_names(&tables),
            names: RenamedName::between(&names_of(&self.before.tables_and_names), &names_then),
            sheets: sheets.renamed(tabs),
        };
        if !renamed.is_empty() {
            for own in parts {
                own.part
                    .respell_formulas(&|formula, place| write(formula, place, &renamed))?;
            }
        }
        Ok(CalledNow::Listed {
            tables: self.tables_once_undone(&tables),
            names: names_then,
            sheets: sheets.once_undone(tabs),
        })
    }

    fn names_once_undone(&self, now: &[CalledName]) -> Vec<CalledName> {
        let (all_before, all_after) = (
            names_of(&self.before.tables_and_names),
            names_of(&self.after.tables_and_names),
        );
        let lists = [&all_before, &all_after, now].map(by_id);
        let added = now
            .iter()
            .filter(|own| !lists[0].contains_key(&(&own.scope, &own.id)));

        let names = all_before.iter().chain(added).filter_map(|own| {
            let states = lists
                .each_ref()
                .map(|list| list.get(&(&own.scope, &own.id)));
            let [was, own_after, own_now] = states;
            let stays = if own_after.is_some() == own_now.is_some() {
                was
            } else {
                own_now
            };
            stays?;
            Some(CalledName {
                name: once_undone(states.map(|state| Some(state?.name.clone())))?,
                ..own.clone()
            })
        });
        names.collect()
    }

    fn new_names(&self, now: &[TableNames]) -> Vec<NewNames> {
        let all_after = tables_of(&self.after.tables_and_names);
        let all_before = tables_of(&self.before.tables_and_names);
        let tables = all_before.into_iter().filter_map(|was| {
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

    fn tables_once_undone(&self, now: &[TableNames]) -> Vec<TableNames> {
        let (all_before, all_after) = (
            tables_of(&self.before.tables_and_names),
            tables_of(&self.after.tables_and_names),
        );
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
