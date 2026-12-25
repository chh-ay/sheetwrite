//! The sheets of linked workbooks follow the document, as tabs do. They have cells and an
//! id, but no tab.

use rustc_hash::FxHashMap;
use sheetwrite_base::{sheet_name_key, CellPos};
use sheetwrite_document::{
    BlockParts, Change, ChangeRefusal, Document, DocumentChanges, DocumentObject, LinkedWorkbook,
    MadeBy, NoRoom, ObjectChange, ObjectChanges, ObjectScope, ObjectType, OnDemandObject, SheetId,
};

use super::undo_record::cell_at;
use crate::calc::{is_external_sheet, parse, serialize, workbook_name_key, Ast};
use crate::convert::usize_from_u32;
use crate::formula_xlsx::renamed_shown_workbooks;
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::store::names::{NameInput, NameTarget};
use crate::store::CellStore;
use crate::types::AbsCellKey;

/// The columns and rows of a sheet that was never here.
type NewSize<'s> = dyn Fn(&SheetId) -> (usize, usize) + 's;

type NamedSheet = (SheetId, String);

/// What the engine still has to do after a change of the document.
struct SheetsToFollow {
    gone: Vec<(SheetHandle, SheetId)>,
    /// With their new names.
    renamed: Vec<(SheetHandle, NamedSheet)>,
    added: Vec<(NamedSheet, SheetData)>,
    /// Formulas with their new texts.
    respelled: Vec<(AbsCellKey, String)>,
    /// Of the linked workbooks, as formulas use them: before, and now with their formulas.
    old_names: Vec<String>,
    new_names: Vec<(String, String)>,
}

/// One that the change was about, before and after it.
struct ChangedWorkbook<'d> {
    before: Option<&'d LinkedWorkbook>,
    now: Option<&'d LinkedWorkbook>,
}

pub(super) fn changes_linked_workbooks(changes: &DocumentChanges) -> bool {
    let is_linked = |object_type| object_type == ObjectType::LinkedWorkbook;
    let mut objects = changes.objects.iter().map(|(key, _)| key.object_type);
    let mut patched = changes.patches.iter().map(|patch| patch.key().object_type);

    objects.any(is_linked) || patched.any(is_linked)
}

fn linked_workbook(object: &DocumentObject) -> Option<&LinkedWorkbook> {
    if let Some(OnDemandObject::LinkedWorkbook(workbook)) = object.on_demand() {
        Some(workbook)
    } else {
        None
    }
}

/// Those with known cells, under the names that formulas use.
fn linked_sheets(document: &Document) -> Vec<NamedSheet> {
    let workbooks = document
        .objects()
        .iter(&ObjectScope::Workbook, ObjectType::LinkedWorkbook)
        .filter_map(linked_workbook);

    workbooks
        .flat_map(|workbook| {
            let read = workbook.sheets.as_slice().iter();
            read.filter(|sheet| !sheet.is_unread).map(|sheet| {
                let name = format!("[{}]{}", workbook.name.as_str(), sheet.name.as_str());
                (sheet.id.clone(), name)
            })
        })
        .collect()
}

fn changed_workbooks<'d>(
    document: &'d Document,
    undo: &'d DocumentChanges,
) -> Vec<ChangedWorkbook<'d>> {
    let whole = undo
        .objects
        .iter()
        .map(|(key, before)| (key.clone(), before));
    let patched = undo
        .patches
        .iter()
        .map(|patch| (patch.key(), Some(patch.whole())));

    whole
        .chain(patched)
        .filter(|(key, _)| key.object_type == ObjectType::LinkedWorkbook)
        .map(|(key, before)| ChangedWorkbook {
            before: before.and_then(linked_workbook),
            now: document.objects().object(&key).and_then(linked_workbook),
        })
        .collect()
}

/// The names of a linked workbook that stand for cells, each with its formula. The others can't be
/// calculated, because only cells have saved values.
fn names_of(workbook: &LinkedWorkbook) -> Vec<(String, String)> {
    let book = workbook.name.as_str();
    let names = workbook.names.as_slice().iter();

    names
        .filter_map(|name| {
            let sheets = workbook.sheets.as_slice();
            let on = match &name.sheet_id {
                Some(id) => sheets.iter().find(|sheet| sheet.id == *id)?.name.as_str(),
                None => "",
            };
            let shown = format!("[{book}]{on}").replace('\'', "''");

            let Ok(Ast::Detached(mut cells)) = parse(name.formula.as_str()) else {
                return None;
            };
            cells.sheet.name = format!("[{book}]{}", cells.sheet.name);
            cells.sheet.quoted = true;
            Some((
                format!("'{shown}'!{}", name.name.as_str()),
                serialize(&Ast::Detached(cells)),
            ))
        })
        .collect()
}

fn book_key(name: &str) -> String {
    sheet_name_key(&format!("[{name}]"))
}

impl CellStore {
    /// Called when the document has changed, with what undoes that. Returns the cells and
    /// formulas that the undo has to write as well. When there is no room, the document is as
    /// it was before.
    pub(super) fn follow_linked_workbooks(
        &mut self,
        undo: &DocumentChanges,
        size_of_new: &NewSize<'_>,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        if !changes_linked_workbooks(undo) {
            return Ok(Vec::new());
        }

        let prepared = self.sheets_to_follow(undo, size_of_new).and_then(|follow| {
            let lost = self.lost_with_links(&follow)?;
            Ok((follow, lost))
        });
        match prepared {
            Ok((follow, lost)) => {
                self.follow_sheets(follow);
                Ok(lost)
            }
            Err(refusal) => {
                let taken_back = self.change_document(undo.clone(), MadeBy::Undo);
                debug_assert!(taken_back.is_ok(), "the undo of a change that was made");
                Err(refusal)
            }
        }
    }

    /// Those of a file, whose sheets then get their saved values.
    pub(crate) fn open_linked_workbooks(
        &mut self,
        workbooks: Vec<LinkedWorkbook>,
        size_of_sheet: &NewSize<'_>,
    ) -> Result<(), ChangeRefusal> {
        let added = workbooks.into_iter().map(|workbook| ObjectChange::Put {
            scope: ObjectScope::Workbook,
            object: OnDemandObject::LinkedWorkbook(Box::new(workbook)).into(),
        });
        let changes = ObjectChanges::new(added.collect()).unwrap_or_default();
        let undo = self
            .change_document(changes.into(), MadeBy::Peer)
            .map_err(ChangeRefusal::Document)?;

        self.follow_linked_workbooks(&undo, size_of_sheet)?;
        Ok(())
    }

    fn sheets_to_follow(
        &self,
        undo: &DocumentChanges,
        size_of_new: &NewSize<'_>,
    ) -> Result<SheetsToFollow, ChangeRefusal> {
        let document = self.document();
        let mut wanted: FxHashMap<SheetId, String> = linked_sheets(document).into_iter().collect();
        let mut gone = Vec::new();
        let mut renamed = Vec::new();
        for (sheet, name) in SheetHandle::enumerate(self.tabs.names().iter()) {
            let Some(sheet_id) = self.tabs.id(sheet).filter(|_| is_external_sheet(name)) else {
                continue;
            };
            match wanted.remove(sheet_id) {
                None => gone.push((sheet, sheet_id.clone())),
                Some(now) if now != *name => renamed.push((sheet, (sheet_id.clone(), now))),
                Some(_) => {}
            }
        }

        let changed = changed_workbooks(document, undo);
        let before = changed.iter().filter_map(|workbook| workbook.before);
        let now = changed.iter().filter_map(|workbook| workbook.now);
        let added = wanted.into_iter().map(|(sheet_id, name)| {
            let size = size_of_new(&sheet_id);
            let cells = self.cells_for(&sheet_id, size)?;
            Ok(((sheet_id, name), cells))
        });
        Ok(SheetsToFollow {
            gone,
            renamed,
            added: added.collect::<Result<_, _>>()?,
            respelled: self.formulas_to_respell(&changed),
            old_names: before.flat_map(names_of).map(|(name, _)| name).collect(),
            new_names: now.flat_map(names_of).collect(),
        })
    }

    /// A linked workbook with another name keeps its formulas, as Excel's Change Source does.
    fn formulas_to_respell(&self, changed: &[ChangedWorkbook<'_>]) -> Vec<(AbsCellKey, String)> {
        let renamed = changed.iter().filter_map(|workbook| {
            let (before, now) = (workbook.before?.name.as_str(), workbook.now?.name.as_str());
            (before != now).then(|| (book_key(before), now))
        });
        let new_names: FxHashMap<String, &str> = renamed.collect();
        if new_names.is_empty() {
            return Vec::new();
        }

        let written = self.written_names();
        let new_name = |book: &str| {
            let new = new_names.get(&book_key(book))?;
            let is_tab = self.sheet_called(book).is_some();
            (!is_tab).then(|| (*new).to_owned())
        };
        let sheets = SheetHandle::enumerate(self.sheets.iter());
        sheets
            .flat_map(|(sheet, data)| {
                let formulas = data.formulas.iter(&self.formula_slots);
                formulas.map(move |(cell, entry)| (AbsCellKey::from_local(sheet, cell), entry))
            })
            .filter_map(|(at, entry)| {
                let text = renamed_shown_workbooks(&entry.source(&written), new_name)?;
                Some((at, text))
            })
            .collect()
    }

    fn lost_with_links(&self, follow: &SheetsToFollow) -> Result<Vec<Change>, ChangeRefusal> {
        let mut lost = Vec::new();
        for &(sheet, _) in &follow.gone {
            lost.extend(self.cells_of_sheet(sheet)?);
        }

        for on_sheet in follow
            .respelled
            .chunk_by(|(one, _), (next, _)| one.sheet == next.sheet)
        {
            let places: Vec<CellPos> = on_sheet
                .iter()
                .filter_map(|(at, _)| cell_at(at.row, at.column))
                .collect();
            if let Some((first, _)) = on_sheet.first() {
                lost.extend(self.as_they_are(first.sheet, &places, BlockParts::Content)?);
            }
        }

        Ok(lost)
    }

    fn follow_sheets(&mut self, follow: SheetsToFollow) {
        let gone: Vec<SheetHandle> = follow.gone.iter().map(|&(sheet, _)| sheet).collect();
        if !gone.is_empty() {
            self.unlink_sheets(&gone);
        }
        for (sheet, sheet_id) in follow.gone {
            self.remove_cells_of_sheet(sheet, &sheet_id);
        }

        let mut names = Vec::with_capacity(follow.renamed.len() + follow.added.len());
        for (sheet, (sheet_id, name)) in follow.renamed {
            let key = sheet_name_key(&name);
            let old_name = self.tabs.rename(sheet, sheet_id, &name, key);
            self.rename_sheet_in_named_formulas(sheet, &old_name, &name);
            names.push(name);
        }
        for ((sheet_id, name), cells) in follow.added {
            let sheet = self.place_for(&sheet_id, cells);
            let key = sheet_name_key(&name);
            self.tabs.link(sheet, Some(sheet_id), name.clone(), key);
            names.push(name);
        }

        self.change_linked_names(&follow.old_names, &follow.new_names);
        for (at, text) in follow.respelled {
            let entry = self.parse_formula_entry(&text, at.sheet, at.row, at.column);
            self.replace_bound_formula(at, entry);
        }
        for name in names {
            self.bind_pending_sheet_formulas(&name);
            self.bind_names_to_sheet(&name);
        }
    }

    fn change_linked_names(&mut self, old: &[String], new: &[(String, String)]) {
        let mut changed = Vec::with_capacity(old.len() + new.len());
        for name in old {
            let names = self.bindings.names.settled();
            changed.extend(names.remove(None, &workbook_name_key(name)));
        }
        for (name, formula) in new {
            let input = NameInput {
                name,
                scope: -1,
                target: NameTarget::Formula(formula),
            };
            changed.extend(self.insert_name(&input).ok());
        }

        self.names_changed(&changed);
    }

    /// New values can have more rows or columns than there were. A linked sheet has no end that a
    /// person sees, so it grows.
    pub(super) fn make_room_in_linked_sheets(
        &mut self,
        changes: &[Change],
    ) -> Result<(), ChangeRefusal> {
        for change in changes {
            let Change::Cells {
                sheet: sheet_id,
                first,
                block,
            } = change
            else {
                continue;
            };
            let linked = self
                .tabs
                .with_id(sheet_id)
                .filter(|&sheet| is_external_sheet(&self.tabs.names()[sheet]));
            let Some(sheet) = linked else {
                continue;
            };

            let cells = &self.sheets[sheet].cells;
            let (row_count, n_cols) = (cells.row_count(), cells.n_cols());
            let size = block.size();
            let last_row = first.row.index().saturating_add(size.rows.get());
            let last_column = first.col.index().saturating_add(size.columns.get());
            // Not by inserting: a reference that reaches past the end stays as it is.
            let has_room = self.resize_rows(sheet.raw(), row_count.max(usize_from_u32(last_row)))
                && self.resize_columns(sheet.raw(), n_cols.max(usize_from_u32(last_column)));
            if !has_room {
                return Err(ChangeRefusal::NoRoom(NoRoom::Memory));
            }
        }

        Ok(())
    }
}
