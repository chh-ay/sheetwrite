//! The document holds the defined names, and decides where they go when cells move. Here is
//! what formulas need of them, which is read again when a name changes.

use sheetwrite_document::{
    DefinedName as NameInDocument, DocumentObject, FileProblems, Formula, NameNotes,
    NameTarget as TargetInDocument, NameText, ObjectChange, ObjectChanges, ObjectKey,
    ObjectRefusal, ObjectScope, ObjectType, ProblemCode, RenamedName, SheetArea,
};

use super::defining::{NameInput, NameRefusal, NameTarget};
use super::{DefinedName, NameTable};
use crate::calc::{parse, workbook_name_key, Ast, NameId, NamedRangeRef};
use crate::cell_area::area_between;
use crate::convert::u32_from_usize;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

/// The name's own sheet; `None` for one of the whole workbook.
type Scope = Option<SheetHandle>;

/// A name that has changed in the document, as it was.
pub(in crate::store) struct ChangedName {
    key: ObjectKey,
    before: Option<NameInDocument>,
}

pub(in crate::store) fn names_among(before: &ObjectChanges) -> Vec<ChangedName> {
    let names = before
        .iter()
        .filter(|(key, _)| key.object_type == ObjectType::DefinedName);

    names
        .map(|(key, object)| ChangedName {
            key: key.clone(),
            before: object.and_then(name_in).cloned(),
        })
        .collect()
}

const fn name_in(object: &DocumentObject) -> Option<&NameInDocument> {
    if let DocumentObject::DefinedName(name) = object {
        Some(name)
    } else {
        None
    }
}

/// For a name of a file that nobody can use here.
pub(crate) fn report_name(problems: &mut FileProblems, name: &str) {
    let message = format!("The name {name} can't be used here.");
    problems.report((ProblemCode::NameNotLoaded, &message), None);
}

/// Whether the name is one of a linked workbook, such as `[Budget.xlsx]!Total`. The document
/// doesn't have it: it is what the other file says.
pub(super) fn is_linked(name: &str) -> bool {
    matches!(parse(name), Ok(Ast::Detached(_)))
}

impl CellStore {
    /// Has the formulas follow the names among changed objects. `renamed` are those with another
    /// spelling.
    pub(in crate::store) fn names_have_changed(
        &mut self,
        before: &ObjectChanges,
        renamed: &[RenamedName],
    ) {
        let rewritten = self.formulas_with_new_names(renamed);
        let ids = self.read_changed_names(&names_among(before));
        self.write_formulas_again(rewritten);
        if !ids.is_empty() {
            self.rebind_name_users(&ids);
        }
    }

    /// Returns the ones that formulas have to read again, see [`Self::rebind_name_users`].
    pub(in crate::store) fn read_changed_names(&mut self, changed: &[ChangedName]) -> Vec<NameId> {
        let mut ids = Vec::with_capacity(changed.len());

        // All old ones first: two names may have traded places.
        for ChangedName { key, before } in changed {
            let old = before.as_ref().zip(self.scope_of(key));
            ids.extend(old.and_then(|(name, scope)| {
                let name_key = workbook_name_key(name.name.as_str());
                self.bindings.names.settled().remove(scope, &name_key)
            }));
        }

        for ChangedName { key, .. } in changed {
            let now = self.document().objects().object(key).and_then(name_in);
            let Some((name, scope)) = now.cloned().zip(self.scope_of(key)) else {
                continue;
            };

            // `check_names` has refused a formula that can't be read.
            if let Some(definition) = self.definition_of(&name, scope) {
                let spelling = name.name.as_str();
                let name_key = workbook_name_key(spelling);
                let names = &mut self.bindings.names;
                ids.extend(names.insert(scope, name_key, spelling, definition));
            }
        }

        ids
    }

    /// Those that the last edit of cells or sheets has changed.
    pub(in crate::store) fn names_changed_along(&self) -> Vec<ChangedName> {
        self.objects_changed_along()
            .map_or_else(Vec::new, |moved| names_among(&moved.previous))
    }

    pub(in crate::store) fn read_names_changed_along(&mut self) -> Vec<NameId> {
        let changed = self.names_changed_along();
        self.read_changed_names(&changed)
    }

    /// Has the formulas follow the names that moved with their cells, and those that read other
    /// cells from each formula: the formulas are in new places.
    pub(in crate::store) fn follow_moved_names(&mut self) {
        let mut ids = self.read_names_changed_along();
        ids.extend(self.bindings.names.read_by_place());
        self.rebind_name_users(&ids);
    }

    /// For a store whose document was read as a whole. No formula is there yet.
    pub(in crate::store) fn read_all_names(&mut self) {
        let keys = self.keys_of_names().into_iter();
        let all: Vec<_> = keys.map(|key| ChangedName { key, before: None }).collect();

        self.read_changed_names(&all);
    }

    /// [`Self::read_all_names`] for a document that was opened, before its first formula is
    /// read. An edit can't bring a name that nobody can read, but a file can: returns those.
    pub(crate) fn read_names_of_opened_document(&mut self) -> FileProblems {
        self.read_all_names();
        self.bind_all_names();

        let mut problems = FileProblems::default();
        for key in self.keys_of_names() {
            let found = self.document().objects().object(&key).and_then(name_in);
            let Some((name, scope)) = found.zip(self.scope_of(&key)) else {
                continue;
            };
            let spelling = name.name.as_str();
            let name_key = workbook_name_key(spelling);
            if self.bindings.names.get(scope, &name_key).is_none() {
                report_name(&mut problems, spelling);
            }
        }
        problems
    }

    /// Whether a name of the document gives another result without an edit, such as one for
    /// `=TODAY()`. Reads no formula.
    pub(crate) fn names_change_by_themselves(&self) -> bool {
        let objects = self.document().objects();
        let keys = self.keys_of_names().into_iter();
        let mut targets =
            keys.filter_map(|key| Some(&objects.object(&key).and_then(name_in)?.target));
        targets.any(|target| {
            matches!(target, TargetInDocument::Formula(formula)
                if self.changes_by_itself(formula.as_str()))
        })
    }

    fn keys_of_names(&self) -> Vec<ObjectKey> {
        let sheets = SheetHandle::enumerate(self.tabs.names().iter());
        let sheet_ids = sheets.filter_map(|(sheet, _)| self.tabs.id(sheet));
        let scopes = sheet_ids.cloned().map(ObjectScope::Sheet);
        let objects = self.document().objects();
        scopes
            .chain([ObjectScope::Workbook])
            .flat_map(|scope| {
                let names = objects.iter(&scope, ObjectType::DefinedName);
                let keys = names.map(|name| ObjectKey::of(name, &scope));
                keys.collect::<Vec<_>>()
            })
            .collect()
    }

    /// Gives the name to the document and reads it. Formulas don't follow yet, so that many
    /// names can be bound at once.
    pub(super) fn put_name(
        &mut self,
        input: &NameInput<'_>,
        notes: NameNotes,
    ) -> Result<NameId, NameRefusal> {
        let scope = self.scope_with(input.scope).ok_or(NameRefusal::Sheet)?;
        let name = NameText::new(input.name).ok_or(NameRefusal::Spelling)?;
        let target = self.target_in_document(input.target)?;

        let change = self.document().name_change(&scope, name, target, notes);
        self.change_name(change, input.name)
            .ok_or(NameRefusal::Table)
    }

    /// `None` when the document has no such name.
    pub(super) fn take_name(&mut self, name: &str, scope: i32) -> Option<NameId> {
        let own_scope = self.scope_with(scope)?;
        let own = self.document().own_name(&own_scope, name)?;
        let key = ObjectKey {
            id: own.id.clone(),
            object_type: ObjectType::DefinedName,
            scope: own_scope,
        };

        self.change_name(ObjectChange::Remove(key), name)
    }

    /// `None` when the document refuses, because the name is taken.
    fn change_name(&mut self, change: ObjectChange, name: &str) -> Option<NameId> {
        let changes = ObjectChanges::new(vec![change])?;
        let before = self.objects.change_objects(changes).ok()?;
        self.read_changed_names(&names_among(&before));

        self.bindings.names.settled().id(&workbook_name_key(name))
    }

    /// Refuses a name whose formula can't be read here.
    pub(in crate::store) fn check_names(
        &self,
        changes: &ObjectChanges,
    ) -> Result<(), ObjectRefusal> {
        let mut names = changes
            .iter()
            .filter_map(|(key, object)| Some((key, object.and_then(name_in)?)));
        let unreadable = names.find(|(_, name)| {
            matches!(&name.target, TargetInDocument::Formula(formula)
                if self.name_formula(name.name.as_str(), formula.as_str()).is_err())
        });

        match unreadable {
            Some((key, _)) => Err(ObjectRefusal::FormulaUnreadable(key.clone())),
            None => Ok(()),
        }
    }

    fn definition_of(&self, name: &NameInDocument, scope: Scope) -> Option<DefinedName> {
        let spelling = name.name.as_str();
        let cells = match &name.target {
            TargetInDocument::Formula(formula) => {
                return self.name_formula(spelling, formula.as_str()).ok();
            }
            TargetInDocument::Cells(cells) => cells,
        };

        let (first, last) = (cells.area.first(), cells.area.last());
        Some(DefinedName::Range(NamedRangeRef {
            name: spelling.to_owned(),
            scope,
            sheet: self.tabs.with_id(&cells.sheet_id)?,
            row_start: first.row.index(),
            col_start: first.col.index(),
            row_end: last.row.index(),
            col_end: last.col.index(),
        }))
    }

    fn target_in_document(&self, target: NameTarget<'_>) -> Result<TargetInDocument, NameRefusal> {
        match target {
            NameTarget::Formula(source) => {
                self.name_formula("", source)?;
                Formula::new(source)
                    .map(TargetInDocument::Formula)
                    .ok_or(NameRefusal::Formula)
            }
            NameTarget::Range { sheet, corners } => {
                let on = SheetHandle::from_raw(sheet);
                let sheet_id = self.tabs.id(on).ok_or(NameRefusal::Sheet)?;
                let cells = &self.sheets[on].cells;
                let [first_row, first_column, last_row, last_column] = corners;
                if !cells.is_inside(last_row, last_column) {
                    return Err(NameRefusal::Range);
                }

                let first = (u32_from_usize(first_row), u32_from_usize(first_column));
                let last = (u32_from_usize(last_row), u32_from_usize(last_column));
                Ok(TargetInDocument::Cells(SheetArea {
                    sheet_id: sheet_id.clone(),
                    area: area_between(first, last).ok_or(NameRefusal::Range)?,
                }))
            }
        }
    }

    /// `None` for a sheet that is gone or has no id yet.
    fn scope_with(&self, scope: i32) -> Option<ObjectScope> {
        u32::try_from(scope).map_or(Some(ObjectScope::Workbook), |sheet| {
            let sheet_id = self.tabs.id(SheetHandle::from_raw(sheet))?;
            Some(ObjectScope::Sheet(sheet_id.clone()))
        })
    }

    /// `None` when the name's own sheet is gone.
    fn scope_of(&self, key: &ObjectKey) -> Option<Scope> {
        match &key.scope {
            ObjectScope::Workbook => Some(None),
            ObjectScope::Sheet(sheet_id) => self.tabs.with_id(sheet_id).map(Some),
        }
    }
}

impl NameTable {
    /// The names that read other cells from each formula that uses them.
    fn read_by_place(&self) -> Vec<NameId> {
        self.entries_with_ids()
            .filter(|(_, entry)| {
                let mut formulas = entry.formulas();
                formulas.any(|(_, _, formula)| formula.positional)
            })
            .map(|(id, _)| id)
            .collect()
    }
}
