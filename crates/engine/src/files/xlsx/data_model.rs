//! Between the data model of a workbook, whose objects name tables and columns by id, and that of an
//! Excel file, which has only names. Only the engine can do it, because the names stand in DAX, too.

mod from_excel;
mod objects;
pub mod save;

use sheetwrite_document::{ChangeError, ColumnId, Document, ObjectId, Problem};
use sheetwrite_xlsx::Definitions;

use self::from_excel::{read_model, ReadModel};
use crate::dax::{check_dax_syntax, DaxFault};
use crate::families::{is_loaded, is_resident, Module};

/// A table of the model: one on a sheet, or one that only the model holds.
#[derive(Debug, Clone)]
pub struct ModelTable {
    pub id: ObjectId,
    /// What formulas here call it.
    pub name: String,
    /// What Excel's model calls it. A query that fills a table on a sheet has a name of its own.
    pub excel_name: String,
    /// Without the calculated ones.
    pub columns: Vec<TableColumn>,
    /// The names that the sheet's columns had when the file was opened. Every other column of
    /// Excel's model is only there. Empty while a file is read.
    pub names_at_opening: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct TableColumn {
    pub id: ColumnId,
    pub name: String,
}

/// The model of a file as a document that has nothing else, and what of it can't be used here.
/// `saved` has the objects that this program wrote beside Excel's model, as changes. The ones that
/// Excel never had in its model stay. `None` while the code for it isn't loaded.
///
/// # Errors
///
/// `saved` breaks a rule of the document. Without its ids, other objects would lose this model's.
#[must_use]
pub fn model_from_excel(
    definitions: &Definitions,
    tables: &[ModelTable],
    saved: &str,
) -> Option<Result<(Document, Vec<Problem>), ChangeError>> {
    if !is_loaded(Module::Objects) || !is_resident(Module::Dax) {
        return None;
    }

    let mut before = Document::default();
    Some(before.change_from_json(saved).map(|_| {
        let ReadModel {
            document, problems, ..
        } = read_model(definitions, tables, &before);
        (document, problems)
    }))
}

const UNREADABLE_DAX: &str = "has a formula that can't be read";

/// The text again, or what is wrong with it, as the rest of a sentence.
fn checked_dax(formula: Option<String>) -> Result<String, String> {
    let text = formula.ok_or(UNREADABLE_DAX)?;
    match check_dax_syntax(&text) {
        Some(Ok(())) => Ok(text),
        Some(Err(DaxFault::UnknownFunction(name))) => Err(format!(
            "uses the function {name}, which isn't available here"
        )),
        Some(Err(DaxFault::Unreadable)) | None => Err(UNREADABLE_DAX.to_owned()),
    }
}

#[cfg(test)]
mod tests;
