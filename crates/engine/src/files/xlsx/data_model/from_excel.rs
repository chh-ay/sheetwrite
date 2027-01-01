//! Finds the tables and columns that the definitions of an Excel file name.

use std::fmt;

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_document::{
    CalculatedColumn, ColumnId, DateTable, DaxFormula, Document, DocumentRefusal, Hierarchy,
    HierarchyLevels, MadeBy, Measure, ModelColumn, ModelName, ObjectChange, ObjectChanges,
    ObjectId, ObjectRefusal, ObjectScope, ObjectType, OnDemandObject, Problem, ProblemCode,
    Relationship,
};
use sheetwrite_xlsx::{
    ColumnName, Definitions, FormulaDefinition, HierarchyDefinition, RelationshipDefinition,
};

use super::objects::{calculated_column, ExcelObject, ModelObject};
use super::{checked_dax, ModelTable, UNREADABLE_DAX};
use crate::dax::names::DaxName;
use crate::dax::with_dax_names;
use sheetwrite_base::same_name;

/// The model of a file. An object that can't be used costs only itself.
#[derive(Debug, Default)]
pub(super) struct ReadModel<'a> {
    /// Has the objects and nothing else. Its rules decide what can be used.
    pub(super) document: Document,
    /// What can't be used, as the file has it. A file that is written anew has to have it again.
    pub(super) unread: Vec<ExcelObject<'a>>,
    /// Why, for each of them.
    pub(super) problems: Vec<Problem>,
}

/// `saved` has what this program saved beside Excel's model: from there an object has its old id,
/// and what Excel's model can't say anything about stays.
pub(super) fn read_model<'a>(
    definitions: &'a Definitions,
    tables: &'a [ModelTable],
    saved: &'a Document,
) -> ReadModel<'a> {
    let mut reader = FromExcel {
        tables,
        saved,
        saved_ids: ModelObject::all(saved)
            .into_iter()
            .map(|object| object.id().as_str())
            .collect(),
        last_numbers: FxHashMap::default(),
        read: ReadModel::default(),
    };
    for (position, found) in ExcelObject::all(definitions) {
        let object = reader.object(found, position);
        if !reader.put(object, &found) {
            reader.read.unread.push(found);
        }
    }
    for object in ModelObject::all(saved) {
        if !reader.is_known_to_excel(object, definitions) {
            reader.put(Ok(object.to_object()), &object);
        }
    }
    reader.read
}

/// The error says why, as the rest of a sentence about the object.
type Translated<T> = Result<T, String>;

struct FromExcel<'a> {
    tables: &'a [ModelTable],
    saved: &'a Document,
    saved_ids: FxHashSet<&'a str>,
    /// The number in the last new id of each kind.
    last_numbers: FxHashMap<&'static str, u32>,
    read: ReadModel<'a>,
}

impl<'a> FromExcel<'a> {
    fn object(&mut self, found: ExcelObject<'_>, position: u32) -> Translated<OnDemandObject> {
        match found {
            ExcelObject::CalculatedColumn(column) => self.calculated_column(column, position),
            ExcelObject::Hierarchy(table, hierarchy) => self.hierarchy(table, hierarchy),
            ExcelObject::DateTable(table, column) => self.date_table(table, column),
            ExcelObject::Relationship(relationship) => self.relationship(relationship),
            ExcelObject::Measure(measure) => self.measure(measure, position),
        }
    }

    /// If Excel's model has the table of a saved object and not the object, somebody deleted it
    /// in Excel. A measure stays, because an older version may have saved it only beside the model.
    fn is_known_to_excel(&self, saved: ModelObject<'_>, definitions: &Definitions) -> bool {
        let has_table = |id: &ObjectId| self.tables.iter().any(|table| table.id == *id);
        match saved {
            ModelObject::CalculatedColumn(one) => has_table(&one.table_id),
            ModelObject::Hierarchy(one) => has_table(&one.table_id),
            ModelObject::DateTable(one) => has_table(&one.id),
            ModelObject::Relationship(one) => {
                has_table(&one.foreign_key.table_id) && has_table(&one.primary_key.table_id)
            }
            ModelObject::Measure(one) => {
                let mut measures = definitions.measures.iter();
                measures.any(|known| same_name(one.name.as_str(), &known.name))
            }
        }
    }

    /// Notes why an object can't be used.
    fn put(&mut self, object: Translated<OnDemandObject>, what: &dyn fmt::Display) -> bool {
        let put = object.and_then(|found| {
            let change = ObjectChange::Put {
                scope: ObjectScope::Workbook,
                object: found.into(),
            };
            let changes = ObjectChanges::new(vec![change]).unwrap_or_default();
            let document = &mut self.read.document;
            document
                .change_tabs_and_objects(Vec::new(), changes, MadeBy::ThisPerson)
                .map_err(|refusal| reason(&refusal).to_owned())
        });
        if let Err(why) = &put {
            let message = format!("The {what} {why}, so it was left out.");
            let problem = Problem::new(ProblemCode::ModelObjectNotLoaded, message);
            self.read.problems.push(problem);
        }
        put.is_ok()
    }

    fn calculated_column(
        &mut self,
        column: &FormulaDefinition,
        position: u32,
    ) -> Translated<OnDemandObject> {
        let table_id = self.table(&column.table)?.id.clone();
        let id = self.id_of(ObjectType::CalculatedColumn, "calculated-column", |saved| {
            matches!(saved, ModelObject::CalculatedColumn(one)
                if one.table_id == table_id && one.name.as_str() == column.name)
        })?;
        Ok(OnDemandObject::CalculatedColumn(CalculatedColumn {
            id,
            name: model_name(&column.name)?,
            formula: self.formula_from_excel(&column.formula)?,
            table_id,
            position,
        }))
    }

    fn measure(
        &mut self,
        measure: &FormulaDefinition,
        position: u32,
    ) -> Translated<OnDemandObject> {
        let id = self.id_of(ObjectType::Measure, "measure", |saved| {
            matches!(saved, ModelObject::Measure(one)
                if same_name(one.name.as_str(), &measure.name))
        })?;
        Ok(OnDemandObject::Measure(Measure {
            id,
            name: model_name(&measure.name)?,
            table_id: self.table(&measure.table)?.id.clone(),
            formula: self.formula_from_excel(&measure.formula)?,
            position,
        }))
    }

    fn relationship(
        &mut self,
        relationship: &RelationshipDefinition,
    ) -> Translated<OnDemandObject> {
        let foreign_key = self.column(&relationship.foreign_key)?;
        let primary_key = self.column(&relationship.primary_key)?;
        let id = self.id_of(ObjectType::Relationship, "relationship", |saved| {
            matches!(saved, ModelObject::Relationship(one)
                if one.foreign_key == foreign_key && one.primary_key == primary_key)
        })?;
        Ok(OnDemandObject::Relationship(Relationship {
            id,
            foreign_key,
            primary_key,
            is_inactive: relationship.is_inactive,
        }))
    }

    fn date_table(&self, table_name: &str, column: &str) -> Translated<OnDemandObject> {
        let table = self.table(table_name)?;
        Ok(OnDemandObject::DateTable(DateTable {
            id: table.id.clone(),
            column_id: self.column_of(table, column)?,
        }))
    }

    fn hierarchy(
        &mut self,
        table_name: &str,
        hierarchy: &HierarchyDefinition,
    ) -> Translated<OnDemandObject> {
        let table = self.table(table_name)?;
        let levels = hierarchy.levels.iter();
        let columns = levels
            .map(|level| self.column_of(table, level))
            .collect::<Translated<Vec<_>>>()?;
        let id = self.id_of(ObjectType::Hierarchy, "hierarchy", |saved| {
            matches!(saved, ModelObject::Hierarchy(one)
                if one.table_id == table.id && one.name.as_str() == hierarchy.name)
        })?;
        Ok(OnDemandObject::Hierarchy(Hierarchy {
            id,
            name: model_name(&hierarchy.name)?,
            levels: HierarchyLevels::new(columns)
                .ok_or("has a column twice, or too many of them")?,
            table_id: table.id.clone(),
        }))
    }

    fn table(&self, excel_name: &str) -> Translated<&'a ModelTable> {
        let found = self.tables.iter().find(|one| one.excel_name == excel_name);
        found.ok_or_else(|| "names a table that isn't there".to_owned())
    }

    fn column(&self, name: &ColumnName) -> Translated<ModelColumn> {
        let table = self.table(&name.table)?;
        Ok(ModelColumn {
            table_id: table.id.clone(),
            column_id: self.column_of(table, &name.column)?,
        })
    }

    fn column_of(&self, table: &ModelTable, name: &str) -> Translated<ColumnId> {
        let of_table = table.columns.iter().find(|one| one.name == name);
        let calculated = || {
            let columns = ModelObject::of_type(&self.read.document, ObjectType::CalculatedColumn);
            let found = calculated_column(columns, &table.id, |one| one.name.as_str() == name)?;
            ColumnId::new(found.id.as_str())
        };
        let id = of_table.map(|one| one.id.clone()).or_else(calculated);
        id.ok_or_else(|| "names a column that isn't there".to_owned())
    }

    fn formula_from_excel(&self, formula: &str) -> Translated<DaxFormula> {
        let named = with_dax_names(&format!("={formula}"), &mut |name| {
            let table = match name {
                DaxName::Table(table) | DaxName::TableOrVariable(table) => table,
                DaxName::Column { .. } | DaxName::MeasureOrColumn(_) => return None,
            };
            let mut tables = self.tables.iter();
            let found = tables.find(|one| same_name(&one.excel_name, table))?;
            Some(found.name.clone())
        });
        DaxFormula::new(&checked_dax(named)?).ok_or_else(|| UNREADABLE_DAX.to_owned())
    }

    /// The id of the saved object that `is_it` finds, or else one that no object of the type has.
    fn id_of(
        &mut self,
        object_type: ObjectType,
        kind: &'static str,
        is_it: impl Fn(ModelObject<'_>) -> bool,
    ) -> Translated<ObjectId> {
        let mut saved = ModelObject::of_type(self.saved, object_type);
        if let Some(known) = saved.find(|object| is_it(*object)) {
            return Ok(known.id().clone());
        }

        let last = self.last_numbers.entry(kind).or_default();
        loop {
            *last += 1;
            let id = ObjectId::new(&format!("{kind}-{last}")).ok_or("is one too many")?;
            if !self.saved_ids.contains(id.as_str()) {
                return Ok(id);
            }
        }
    }
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "most refusals are about sheets and cells, which a model hasn't"
)]
const fn reason(refusal: &DocumentRefusal) -> &'static str {
    match refusal {
        DocumentRefusal::Object(ObjectRefusal::NameTaken(_)) => "has the name of another one",
        DocumentRefusal::Object(ObjectRefusal::RelatesTableToItself(_)) => {
            "leads from a table to itself"
        }
        DocumentRefusal::Object(
            ObjectRefusal::ColumnsAlreadyRelated(_)
            | ObjectRefusal::TablesAlreadyRelated(_)
            | ObjectRefusal::ClosesRelationshipCycle(_),
        ) => "would connect two tables a second time",
        DocumentRefusal::Object(ObjectRefusal::TooMany(_)) => "is one too many",
        _ => "can't be used here",
    }
}

fn model_name(name: &str) -> Translated<ModelName> {
    ModelName::new(name).ok_or_else(|| "has a name that can't be used here".to_owned())
}
