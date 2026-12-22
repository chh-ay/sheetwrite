//! A file's defined names in the store and back. The store holds what a name
//! refers to, so row, column and sheet edits move it; the file's record
//! keeps the rest, such as the name's comment.

use super::export::{file_spelling, LinkedBooks};
use super::import::editor_spelling;
use super::*;

/// What a reserved name such as `_xlnm.Print_Area` starts with.
const RESERVED_NAME: &str = "_xlnm.";
/// The reserved names Excel's name manager shows, without their prefix.
const SHEET_NAMES: [&str; 2] = ["Print_Area", "Print_Titles"];

/// A name as the store holds it, and the sheet it is local to.
type StoreName<'a> = (&'a str, Option<SheetHandle>);

/// A named formula the store holds and no name written so far took.
struct Held<'a> {
    scope: Option<SheetHandle>,
    name: &'a str,
    source: &'a str,
}

impl CellStore {
    /// Defines the file's names in the store. One the store cannot take,
    /// such as a name of a linked workbook, stays with the file only, and a
    /// formula that uses it is `#NAME?`.
    pub(super) fn import_names(&mut self, imported: &mut XlsxWorkbook, books: &[Option<String>]) {
        let mut sources = Vec::with_capacity(imported.workbook.defined_names.len());
        for defined in &imported.workbook.defined_names {
            let source = editor_spelling(&defined.formula, true, books);
            let taken = imported
                .store_name(defined)
                .is_some_and(|(name, scope)| self.import_name(name, scope, &source));
            sources.push(taken.then_some(source));
        }
        if sources.iter().any(Option::is_some) {
            self.bind_name_definitions();
        }
        imported.name_sources = sources;
    }

    /// Whether the store took `name` as `source`; its uses are not bound yet.
    fn import_name(&mut self, name: &str, scope: Option<SheetHandle>, source: &str) -> bool {
        let scope_number = scope.map_or(Ok(-1), |sheet| i32::try_from(sheet.raw()));
        scope_number.is_ok_and(|number| self.defined_name_scope(name, number).is_ok())
            && self
                .insert_transferred_named_formula(scope, name.to_owned(), source.to_owned())
                .is_ok()
    }

    /// The names of `file` with the formulas the store holds for them now,
    /// then the store's names that `file` lacks. `written` are the sheets
    /// written, whose places a name local to a sheet is saved with.
    pub(super) fn exported_names(
        &self,
        file: &XlsxWorkbook,
        written: &[SheetHandle],
        links: &mut LinkedBooks,
    ) -> Vec<DefinedName> {
        let sources = self.named_formula_sources();
        let mut held: Vec<Held<'_>> = sources
            .map(|(scope, name, source)| Held {
                scope,
                name,
                source,
            })
            .collect();
        let mut names = Vec::new();
        for (index, defined) in file.workbook.defined_names.iter().enumerate() {
            let imported = file.name_sources.get(index).and_then(Option::as_deref);
            let formula = match imported {
                None => defined.formula.clone(),
                Some(source) => match take_formula(file, defined, source, &mut held) {
                    // A name the store no longer holds was deleted.
                    None => continue,
                    Some(Kept::AsRead) => defined.formula.clone(),
                    Some(Kept::Now(now)) => file_spelling(now, links),
                },
            };
            let scope = file.name_sheet(defined);
            names.extend(place(scope, written).map(|sheet| DefinedName {
                sheet,
                formula,
                ..defined.clone()
            }));
        }
        for added in held {
            let Some(sheet) = place(added.scope, written) else {
                continue;
            };
            let reserved = sheet.is_some() && SHEET_NAMES.contains(&added.name);
            let prefix = if reserved { RESERVED_NAME } else { "" };
            names.push(DefinedName {
                name: Some(format!("{prefix}{}", added.name)),
                sheet,
                formula: file_spelling(added.source, links),
                ..DefinedName::default()
            });
        }
        names
    }
}

impl XlsxWorkbook {
    /// The sheet `defined` is local to.
    fn name_sheet(&self, defined: &DefinedName) -> Option<SheetHandle> {
        let sheet = self.sheets.get(usize_from_u32(defined.sheet?))?;
        Some(SheetHandle::from_raw(sheet.handle))
    }

    /// The name the store holds `defined` under and the sheet it is local
    /// to; `None` for a name only Excel reads.
    fn store_name<'n>(&self, defined: &'n DefinedName) -> Option<StoreName<'n>> {
        let scope = self.name_sheet(defined);
        if scope.is_none() && defined.sheet.is_some() {
            return None;
        }
        let name = defined.name.as_deref()?;
        match name.strip_prefix(RESERVED_NAME) {
            None => Some((name, scope)),
            Some(shown) if scope.is_some() && SHEET_NAMES.contains(&shown) => Some((shown, scope)),
            Some(_) => None,
        }
    }
}

/// The formula of a name that was read from the file.
enum Kept<'a> {
    /// The store holds it as it was read, so the file's text stands.
    AsRead,
    /// The store's text, changed since, or with a linked book to number again.
    Now(&'a str),
}

/// Takes the formula of `defined`, which the store got as `imported`, out of
/// `held`; `None` when the store no longer has the name.
fn take_formula<'a>(
    file: &XlsxWorkbook,
    defined: &DefinedName,
    imported: &str,
    held: &mut Vec<Held<'a>>,
) -> Option<Kept<'a>> {
    let (name, scope) = file.store_name(defined)?;
    let at = held
        .iter()
        .position(|entry| entry.scope == scope && entry.name == name)?;
    let source = held.swap_remove(at).source;
    if source == imported && !source.contains('[') {
        Some(Kept::AsRead)
    } else {
        Some(Kept::Now(source))
    }
}

/// The `localSheetId` of a name local to `scope`: `Some(None)` for a name of
/// the workbook, `None` when the sheet is not among those `written`.
#[expect(
    clippy::option_option,
    reason = "the outer level says whether the name is written at all"
)]
fn place(scope: Option<SheetHandle>, written: &[SheetHandle]) -> Option<Option<u32>> {
    let Some(sheet) = scope else {
        return Some(None);
    };
    let index = written.iter().position(|handle| *handle == sheet)?;
    Some(Some(u32_from_usize(index)))
}
