//! Finds the tables and columns that the definitions of an Excel file name.

use sheetwrite_document::{
    CalculatedColumn, ColumnId, DateTable, DaxFormula, Document, DocumentObject, DocumentRefusal,
    Hierarchy, HierarchyLevels, MadeBy, Measure, ModelColumn, ModelName, ObjectChange,
    ObjectChanges, ObjectId, ObjectRefusal, ObjectScope, ObjectType, OnDemandObject, Problem,
    ProblemCode, Relationship,
};
use sheetwrite_xlsx::{
    ColumnName, Definitions, FormulaDefinition, HierarchyDefinition, RelationshipDefinition,
    TableDefinition,
};

use super::{checked_dax, objects_of, ModelTable, MODEL_TYPES, UNREADABLE_DAX};
use crate::calc::same_name;
use crate::dax::names::DaxName;
use crate::dax::with_dax_names;

/// The model of a file. An object that can't be used costs only itself.
#[derive(Debug, Default)]
pub(super) struct ReadModel {
    /// Has the objects and nothing else. Its rules decide what can be used.
    pub(super) document: Document,
    /// What can't be used, as the file has it. A file that is written anew has to have it again.
    pub(super) unread: Definitions,
    /// Why, for each of them.
    pub(super) problems: Vec<Problem>,
}

/// `saved` has what this program saved beside Excel's model: from there an object has its old id,
/// and what Excel's model can't say anything about stays.
pub(super) fn read_model(
    definitions: &Definitions,
    tables: &[ModelTable],
    saved: &Document,
) -> ReadModel {
    let mut reader = FromExcel {
        tables,
        saved,
        read: ReadModel::default(),
    };
    reader.read(definitions);
    reader.keep_unknown_to_excel(definitions);
    reader.read
}

/// The error says why, as the rest of a sentence about the object.
type Translated<T> = Result<T, String>;

struct FromExcel<'a> {
    tables: &'a [ModelTable],
    saved: &'a Document,
    read: ReadModel,
}

impl FromExcel<'_> {
    fn read(&mut self, definitions: &Definitions) {
        // Hierarchies can name calculated columns, so those come first.
        for table in &definitions.tables {
            let mut unread = TableDefinition {
                name: table.name.clone(),
                ..TableDefinition::default()
            };
            for (position, column) in (0..).zip(&table.calculated_columns) {
                let what = format!("The calculated column {}[{}]", column.table, column.name);
                if !self.put(self.calculated_column(column, position), &what) {
                    unread.calculated_columns.push(column.clone());
                }
            }
            self.read.unread.tables.push(unread);
        }

        for (index, table) in definitions.tables.iter().enumerate() {
            for hierarchy in &table.hierarchies {
                let what = format!("The hierarchy {}[{}]", table.name, hierarchy.name);
                if !self.put(self.hierarchy(&table.name, hierarchy), &what) {
                    let unread = &mut self.read.unread.tables[index];
                    unread.hierarchies.push(hierarchy.clone());
                }
            }
            if let Some(column) = &table.date_column {
                let what = format!("The mark of the date table {}", table.name);
                if !self.put(self.date_table(&table.name, column), &what) {
                    self.read.unread.tables[index].date_column = Some(column.clone());
                }
            }
        }
        for relationship in &definitions.relationships {
            let (foreign, primary) = (&relationship.foreign_key, &relationship.primary_key);
            let what = format!("The relationship from {foreign} to {primary}");
            if !self.put(self.relationship(relationship), &what) {
                self.read.unread.relationships.push(relationship.clone());
            }
        }
        for (position, measure) in (0..).zip(&definitions.measures) {
            let what = format!("The measure {}", measure.name);
            if !self.put(self.measure(measure, position), &what) {
                self.read.unread.measures.push(measure.clone());
            }
        }
    }

    /// Adds the saved objects of tables that Excel's model doesn't have. If it has the table,
    /// somebody deleted the object in Excel. A measure stays in both cases, because an older
    /// version may have saved it only beside the model.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the model has no other types"
    )]
    fn keep_unknown_to_excel(&mut self, definitions: &Definitions) {
        let tables = self.tables;
        let is_unknown = |id: &ObjectId| tables.iter().all(|table| table.id != *id);
        let has_measure = |name: &str| {
            let mut measures = definitions.measures.iter();
            measures.any(|one| same_name(name, &one.name))
        };
        for object in MODEL_TYPES
            .into_iter()
            .flat_map(|object_type| objects_of(self.saved, object_type))
            .filter_map(DocumentObject::on_demand)
        {
            let (stays, what) = match object {
                OnDemandObject::CalculatedColumn(one) => (
                    is_unknown(&one.table_id),
                    format!("The calculated column {}", one.name.as_str()),
                ),
                OnDemandObject::Hierarchy(one) => (
                    is_unknown(&one.table_id),
                    format!("The hierarchy {}", one.name.as_str()),
                ),
                OnDemandObject::DateTable(one) => (
                    is_unknown(&one.id),
                    format!("The mark of the date table {}", one.id.as_str()),
                ),
                OnDemandObject::Relationship(one) => (
                    is_unknown(&one.foreign_key.table_id) || is_unknown(&one.primary_key.table_id),
                    format!("The relationship {}", one.id.as_str()),
                ),
                OnDemandObject::Measure(one) => (
                    !has_measure(one.name.as_str()),
                    format!("The measure {}", one.name.as_str()),
                ),
                _ => continue,
            };
            if stays {
                self.put(Ok(object.clone()), &what);
            }
        }
    }

    /// Notes why an object can't be used. `what` is its name for a person.
    fn put(&mut self, object: Translated<OnDemandObject>, what: &str) -> bool {
        let put = object.and_then(|object| {
            let change = ObjectChange::Put {
                scope: ObjectScope::Workbook,
                object: object.into(),
            };
            let changes = ObjectChanges::new(vec![change]).unwrap_or_default();
            let document = &mut self.read.document;
            document
                .change_tabs_and_objects(Vec::new(), changes, MadeBy::ThisPerson)
                .map_err(|refusal| reason(&refusal).to_owned())
        });
        if let Err(why) = &put {
            let message = format!("{what} {why}, so it was left out.");
            let problem = Problem::new(ProblemCode::ModelObjectNotLoaded, message);
            self.read.problems.push(problem);
        }
        put.is_ok()
    }

    fn calculated_column(
        &self,
        column: &FormulaDefinition,
        position: u32,
    ) -> Translated<OnDemandObject> {
        let table_id = self.table(&column.table)?.id.clone();
        let id = self.id_of(ObjectType::CalculatedColumn, "calculated-column", |saved| {
            matches!(saved, OnDemandObject::CalculatedColumn(one)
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

    fn measure(&self, measure: &FormulaDefinition, position: u32) -> Translated<OnDemandObject> {
        let id = self.id_of(ObjectType::Measure, "measure", |saved| {
            matches!(saved, OnDemandObject::Measure(one)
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

    fn relationship(&self, relationship: &RelationshipDefinition) -> Translated<OnDemandObject> {
        let foreign_key = self.column(&relationship.foreign_key)?;
        let primary_key = self.column(&relationship.primary_key)?;
        let id = self.id_of(ObjectType::Relationship, "relationship", |saved| {
            matches!(saved, OnDemandObject::Relationship(one)
                if one.foreign_key == foreign_key && one.primary_key == primary_key)
        })?;
        Ok(OnDemandObject::Relationship(Relationship {
            id,
            foreign_key,
            primary_key,
            is_inactive: relationship.is_inactive,
        }))
    }

    fn date_table(&self, table: &str, column: &str) -> Translated<OnDemandObject> {
        let table = self.table(table)?;
        Ok(OnDemandObject::DateTable(DateTable {
            id: table.id.clone(),
            column_id: self.column_of(table, column)?,
        }))
    }

    fn hierarchy(
        &self,
        table: &str,
        hierarchy: &HierarchyDefinition,
    ) -> Translated<OnDemandObject> {
        let table = self.table(table)?;
        let levels = hierarchy.levels.iter();
        let columns = levels.map(|level| self.column_of(table, level));
        let columns = columns.collect::<Translated<Vec<_>>>()?;
        let id = self.id_of(ObjectType::Hierarchy, "hierarchy", |saved| {
            matches!(saved, OnDemandObject::Hierarchy(one)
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

    fn table(&self, excel_name: &str) -> Translated<&ModelTable> {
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
            let mut columns = objects_of(&self.read.document, ObjectType::CalculatedColumn);
            let found = columns.find(|object| {
                matches!(object.on_demand(), Some(OnDemandObject::CalculatedColumn(one))
                    if one.table_id == table.id && one.name.as_str() == name)
            })?;
            ColumnId::new(found.id().as_str())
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
        &self,
        object_type: ObjectType,
        kind: &str,
        is_it: impl Fn(&OnDemandObject) -> bool,
    ) -> Translated<ObjectId> {
        let mut saved = objects_of(self.saved, object_type);
        if let Some(known) = saved.find(|object| object.on_demand().is_some_and(&is_it)) {
            return Ok(known.id().clone());
        }

        let is_free = |id: &ObjectId| {
            let mut known = [self.saved, &self.read.document]
                .into_iter()
                .flat_map(|document| objects_of(document, object_type));
            known.all(|object| object.id() != id)
        };
        let mut ids = (1_u32..).filter_map(|number| ObjectId::new(&format!("{kind}-{number}")));
        ids.find(is_free)
            .ok_or_else(|| "is one too many".to_owned())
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
