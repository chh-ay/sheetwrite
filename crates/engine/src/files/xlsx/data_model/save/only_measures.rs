//! Whether somebody changed only measures since the file was opened, so that the rest of Excel's
//! model can stay as it is.

use rustc_hash::FxHashMap;
use sheetwrite_document::{Document, Measure, ObjectType, OnDemandObject};
use sheetwrite_xlsx::FormulaDefinition;

use super::{definitions_for_excel, has_rows, ModelRows, OldModel};
use crate::calc::same_name;
use crate::files::xlsx::data_model::from_excel::read_model;
use crate::files::xlsx::data_model::objects::{ExcelObject, ModelObject};
use crate::files::xlsx::data_model::ModelTable;

/// The measures that Excel's model needs now. `None` if something else of it was changed too, or
/// if Excel can't hold a measure. Changed cells don't count: as in Excel, the model has them after
/// its next refresh.
pub(super) fn measures_alone(
    file: &OldModel,
    tables: &[ModelTable],
    document: &Document,
    rows: &ModelRows,
    written_queries: &[String],
) -> Option<Vec<FormulaDefinition>> {
    let is_as_before = |table: &ModelTable| {
        let query_stays = file.table(&table.excel_name).is_some_and(|(_, known)| {
            let mut query = known.source.query().into_iter();
            query.all(|one| written_queries.contains(&one.name))
        });
        query_stays && has_columns_of_opening(table, rows)
    };
    // The file's model as it is when somebody opens it.
    let opened = read_model(&file.definitions, tables, document);
    if !tables.iter().all(is_as_before) || others(&opened.document) != others(document) {
        return None;
    }

    let in_file: FxHashMap<_, _> = file
        .definitions
        .measures
        .iter()
        .map(|one| (one.name.as_str(), one))
        .collect();
    let at_opening: FxHashMap<_, _> = measures(&opened.document)
        .map(|one| (one.id.as_str(), one))
        .collect();
    let objects = ModelObject::all(document);
    let for_excel = definitions_for_excel(&objects, tables).ok()?.measures;
    let now = objects.iter().filter_map(|object| object.measure());
    let mut wanted: Vec<_> = now
        .zip(for_excel)
        .map(|(one, written)| {
            // Excel's own spelling of a formula stays.
            let before = at_opening.get(one.id.as_str());
            let same = before.filter(|old| is_same(old, one));
            let known = same.and_then(|old| in_file.get(old.name.as_str()));
            known.map_or(written, |spelled| (*spelled).clone())
        })
        .collect();
    for unread in opened.unread {
        if let ExcelObject::Measure(measure) = unread {
            if !wanted.iter().any(|one| same_name(&one.name, &measure.name)) {
                wanted.push(measure.clone());
            }
        }
    }
    Some(wanted)
}

/// Whether the sheet's columns are still called as they were. An older document doesn't know it.
fn has_columns_of_opening(table: &ModelTable, rows: &ModelRows) -> bool {
    let before = &table.names_at_opening;
    if before.is_empty() {
        return !has_rows(table, rows);
    }
    let mut now = table.columns.iter();
    table.columns.len() == before.len() && now.all(|column| before.contains(&column.name))
}

/// All but the measures, in an order that two documents share. The position of a calculated column
/// says nothing to Excel.
fn others(document: &Document) -> Vec<OnDemandObject> {
    let mut objects = ModelObject::all(document);
    objects.retain(|object| object.measure().is_none());
    objects.sort_by(|one, other| one.id().as_str().cmp(other.id().as_str()));
    let without_position = |object: ModelObject<'_>| {
        let mut object = object.to_object();
        if let OnDemandObject::CalculatedColumn(column) = &mut object {
            column.position = 0;
        }
        object
    };
    objects.into_iter().map(without_position).collect()
}

fn measures(document: &Document) -> impl Iterator<Item = &Measure> {
    let objects = ModelObject::of_type(document, ObjectType::Measure);
    objects.filter_map(|object| object.measure())
}

fn is_same(one: &Measure, other: &Measure) -> bool {
    one.name == other.name && one.table_id == other.table_id && one.formula == other.formula
}
