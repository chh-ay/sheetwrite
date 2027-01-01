//! The names of a document that was opened. Reading one needs the parser, so they wait until
//! somebody needs the formulas.

use sheetwrite_base::a1_notation::{
    sheet_name_needs_quotes, write_column_letters, write_sheet_name,
};
use sheetwrite_base::{Area, CellPos};
use sheetwrite_document::{
    DefinedName, DocumentObject, FileProblems, NameTarget as StatedTarget, ObjectScope, ObjectType,
    ProblemCode,
};

use super::{NameInput, NameRefusal, NameTarget};
use crate::calc::NameId;
use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

pub(crate) fn report_name(problems: &mut FileProblems, name: &str) {
    let message = format!("The name {name} can't be used here.");
    problems.report((ProblemCode::NameNotLoaded, &message), None);
}

impl CellStore {
    /// Lets formulas use the names of the document. Returns those that the engine can't read.
    pub(crate) fn read_document_names(&mut self) -> FileProblems {
        let of_document = self.document_names();
        let names: Vec<_> = of_document
            .map(|(sheet, name)| (sheet, name.clone()))
            .collect();

        let mut problems = FileProblems::default();
        let mut ids = Vec::with_capacity(names.len());
        for (sheet, name) in names {
            match self.insert_document_name(sheet, &name) {
                Ok(id) => ids.push(id),
                Err(_) => report_name(&mut problems, name.name.as_str()),
            }
        }
        if !ids.is_empty() {
            self.bind_inserted_names(&ids);
        }
        problems
    }

    /// Whether a name of the document gives another result without an edit.
    pub(crate) fn document_names_change_by_themselves(&self) -> bool {
        self.document_names().any(|(_, name)| {
            matches!(&name.target, StatedTarget::Formula(formula)
                if self.changes_by_itself(formula.as_str()))
        })
    }

    /// With the sheet that a name belongs to; `None` for one of the workbook.
    fn document_names(&self) -> impl Iterator<Item = (Option<SheetHandle>, &DefinedName)> {
        let objects = self.document().objects();
        let sheets = SheetHandle::all(&self.sheets).filter_map(|sheet| {
            let scope = ObjectScope::Sheet(self.tabs.id(sheet)?.clone());
            Some((Some(sheet), scope))
        });
        let scopes = std::iter::once((None, ObjectScope::Workbook)).chain(sheets);
        scopes.flat_map(move |(sheet, scope)| {
            let of_scope = objects.iter(&scope, ObjectType::DefinedName);
            let names: Vec<_> = of_scope
                .filter_map(|object| match object {
                    DocumentObject::DefinedName(name) => Some((sheet, name)),
                    _ => None,
                })
                .collect();
            names
        })
    }

    fn insert_document_name(
        &mut self,
        sheet: Option<SheetHandle>,
        name: &DefinedName,
    ) -> Result<NameId, NameRefusal> {
        let scope = sheet.map_or(-1, |own| own.raw().cast_signed());
        let name_text = name.name.as_str();
        let input = |target| NameInput {
            name: name_text,
            scope,
            target,
        };
        let cells = match &name.target {
            StatedTarget::Formula(formula) => {
                return self.insert_name(&input(NameTarget::Formula(formula.as_str())));
            }
            StatedTarget::Cells(cells) => cells,
        };

        let on_sheet = self.tabs.with_id(&cells.sheet_id);
        let target_sheet = on_sheet.ok_or(NameRefusal::Sheet)?;
        let (first, last) = (cells.area.first(), cells.area.last());
        let corners = [
            first.row.index(),
            first.col.index(),
            last.row.index(),
            last.col.index(),
        ];
        let range = NameTarget::Range {
            sheet: target_sheet.raw(),
            corners: corners.map(usize_from_u32),
        };
        match self.insert_name(&input(range)) {
            // The cells go past those that the sheet has, as those of a whole column do.
            Err(NameRefusal::Range) => {
                let formula = fixed_reference(&self.tabs.names()[target_sheet], cells.area);
                self.insert_name(&input(NameTarget::Formula(&formula)))
            }
            inserted => inserted,
        }
    }
}

/// Such as `=Data!$A$1:$B$9`: another cell reads the same cells by it.
fn fixed_reference(sheet_name: &str, area: Area) -> String {
    let mut text = "=".to_owned();
    write_sheet_name(sheet_name, sheet_name_needs_quotes(sheet_name), &mut text);
    text.push('!');
    write_fixed_cell(area.first(), &mut text);
    text.push(':');
    write_fixed_cell(area.last(), &mut text);
    text
}

fn write_fixed_cell(cell: CellPos, out: &mut String) {
    out.push('$');
    write_column_letters(cell.col.index(), out);
    out.push('$');
    out.push_str(&(cell.row.index() + 1).to_string());
}
