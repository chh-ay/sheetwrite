//! Between the data model of a workbook, whose objects name tables and columns by id, and that of an
//! Excel file, which has only names. Only the engine can do it, because the names stand in DAX, too.

mod from_excel;
pub mod save;

use sheetwrite_document::{
    CalculatedColumn, ChangeError, ColumnId, DateTable, Document, DocumentObject, Hierarchy,
    Measure, ObjectId, ObjectScope, ObjectType, OnDemandObject, Problem, Relationship,
};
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
}

#[derive(Debug, Clone)]
pub struct TableColumn {
    pub id: ColumnId,
    pub name: String,
}

/// The calculated columns first, because hierarchies can name them.
const MODEL_TYPES: [ObjectType; 5] = [
    ObjectType::CalculatedColumn,
    ObjectType::Hierarchy,
    ObjectType::DateTable,
    ObjectType::Relationship,
    ObjectType::Measure,
];

fn objects_of(
    document: &Document,
    object_type: ObjectType,
) -> impl Iterator<Item = &DocumentObject> {
    let scope = ObjectScope::Workbook;
    document.objects().iter(&scope, object_type)
}

/// What a workbook's data model holds besides its tables.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ModelObjects {
    pub(crate) relationships: Vec<Relationship>,
    pub(crate) measures: Vec<Measure>,
    pub(crate) calculated_columns: Vec<CalculatedColumn>,
    pub(crate) date_tables: Vec<DateTable>,
    pub(crate) hierarchies: Vec<Hierarchy>,
}

impl ModelObjects {
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the lists have no other types"
    )]
    fn of(document: &Document) -> Self {
        let mut all = Self::default();
        for object in MODEL_TYPES
            .into_iter()
            .flat_map(|object_type| objects_of(document, object_type))
            .filter_map(DocumentObject::on_demand)
        {
            match object {
                OnDemandObject::Relationship(one) => all.relationships.push(one.clone()),
                OnDemandObject::Measure(one) => all.measures.push(one.clone()),
                OnDemandObject::CalculatedColumn(one) => all.calculated_columns.push(one.clone()),
                OnDemandObject::DateTable(one) => all.date_tables.push(one.clone()),
                OnDemandObject::Hierarchy(one) => all.hierarchies.push(one.clone()),
                _ => {}
            }
        }
        all.measures.sort_by_key(|one| one.position);
        all.calculated_columns.sort_by_key(|one| one.position);
        all
    }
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
