//! Finds the tables and columns that the definitions of an Excel file name.

use sheetwrite_document::{
    CalculatedColumn, ColumnId, DateTable, DaxFormula, Document, DocumentRefusal, Hierarchy,
    HierarchyLevels, MadeBy, Measure, ModelColumn, ModelName, ObjectChange, ObjectChanges,
    ObjectId, ObjectRefusal, ObjectScope, OnDemandObject, Problem, ProblemCode, Relationship,
};
use sheetwrite_xlsx::{
    ColumnName, Definitions, FormulaDefinition, HierarchyDefinition, RelationshipDefinition,
    TableDefinition,
};

use super::{checked_dax, ModelObjects, ModelTable, UNREADABLE_DAX};
use crate::calc::same_name;
use crate::dax::names::DaxName;
use crate::dax::with_dax_names;

/// The model of a file that is opened. `saved` stays where Excel's model can't say anything.
pub(super) fn opened_model(
    definitions: &Definitions,
    tables: &[ModelTable],
    saved: &ModelObjects,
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

type Translated<T> = Result<T, Problem>;

struct FromExcel<'a> {
    tables: &'a [ModelTable],
    /// What this program saved beside Excel's model: from here an object has its old id.
    saved: &'a ModelObjects,
    read: ReadModel,
}

/// The model of a file. An object that can't be used costs only itself.
#[derive(Debug, Default)]
pub(crate) struct ReadModel {
    pub(crate) objects: ModelObjects,
    /// Has the same objects and nothing else. Its rules decide what can be used.
    pub(super) document: Document,
    /// What can't be used, as the file has it. A file that is written anew has to have it again.
    pub(crate) unread: Definitions,
    /// Why, for each of them.
    pub(crate) problems: Vec<Problem>,
}

pub(crate) fn read_model(
    definitions: &Definitions,
    tables: &[ModelTable],
    saved: &ModelObjects,
) -> ReadModel {
    let mut reader = FromExcel {
        tables,
        saved,
        read: ReadModel::default(),
    };
    reader.read(definitions);
    reader.read
}

impl FromExcel<'_> {
    fn read(&mut self, definitions: &Definitions) {
        // Hierarchies can name calculated columns, so those come first.
        for table in &definitions.tables {
            let calculated_columns = self.read_calculated_columns(table);
            self.read.unread.tables.push(TableDefinition {
                name: table.name.clone(),
                calculated_columns,
                ..TableDefinition::default()
            });
        }

        for (index, table) in definitions.tables.iter().enumerate() {
            for hierarchy in &table.hierarchies {
                let what = || format!("The hierarchy {}[{}]", table.name, hierarchy.name);
                let read = self.hierarchy(&table.name, hierarchy, &what);
                match self.allowed(read, &what, OnDemandObject::Hierarchy) {
                    Some(object) => self.read.objects.hierarchies.push(object),
                    None => self.read.unread.tables[index]
                        .hierarchies
                        .push(hierarchy.clone()),
                }
            }
            if let Some(column) = &table.date_column {
                let what = || format!("The mark of the date table {}", table.name);
                let read = self.date_table(&table.name, column, &what);
                match self.allowed(read, &what, OnDemandObject::DateTable) {
                    Some(object) => self.read.objects.date_tables.push(object),
                    None => self.read.unread.tables[index].date_column = Some(column.clone()),
                }
            }
        }
        for relationship in &definitions.relationships {
            let what = || {
                let (foreign, primary) = (&relationship.foreign_key, &relationship.primary_key);
                format!(
                    "The relationship from {}[{}] to {}[{}]",
                    foreign.table, foreign.column, primary.table, primary.column
                )
            };
            let read = self.relationship(relationship, &what);
            match self.allowed(read, &what, OnDemandObject::Relationship) {
                Some(object) => self.read.objects.relationships.push(object),
                None => self.read.unread.relationships.push(relationship.clone()),
            }
        }
        for (position, measure) in (0..).zip(&definitions.measures) {
            let what = || format!("The measure {}", measure.name);
            let read = self.measure(measure, position, &what);
            match self.allowed(read, &what, OnDemandObject::Measure) {
                Some(object) => self.read.objects.measures.push(object),
                None => self.read.unread.measures.push(measure.clone()),
            }
        }
    }

    /// Gives back those that can't be used.
    fn read_calculated_columns(&mut self, table: &TableDefinition) -> Vec<FormulaDefinition> {
        let mut unread = Vec::new();
        for (position, column) in (0..).zip(&table.calculated_columns) {
            let what = || format!("The calculated column {}[{}]", column.table, column.name);
            let read = self.calculated_column(column, position, &what);
            match self.allowed(read, &what, OnDemandObject::CalculatedColumn) {
                Some(object) => self.read.objects.calculated_columns.push(object),
                None => unread.push(column.clone()),
            }
        }
        unread
    }

    /// Adds the saved objects of tables that Excel's model doesn't have. If it has the table,
    /// somebody deleted the object in Excel. A measure stays in both cases, because an older
    /// version may have saved it only beside the model.
    fn keep_unknown_to_excel(&mut self, definitions: &Definitions) {
        let saved = self.saved;
        let tables = self.tables;
        let is_unknown = |id: &ObjectId| tables.iter().all(|table| table.id != *id);

        let columns = saved.calculated_columns.iter();
        for column in columns.filter(|one| is_unknown(&one.table_id)) {
            let what = || format!("The calculated column {}", column.name.as_str());
            let kept = self.allowed(Ok(column.clone()), &what, OnDemandObject::CalculatedColumn);
            self.read.objects.calculated_columns.extend(kept);
        }
        let hierarchies = saved.hierarchies.iter();
        for hierarchy in hierarchies.filter(|one| is_unknown(&one.table_id)) {
            let what = || format!("The hierarchy {}", hierarchy.name.as_str());
            let kept = self.allowed(Ok(hierarchy.clone()), &what, OnDemandObject::Hierarchy);
            self.read.objects.hierarchies.extend(kept);
        }
        for mark in saved.date_tables.iter().filter(|one| is_unknown(&one.id)) {
            let what = || format!("The mark of the date table {}", mark.id.as_str());
            let kept = self.allowed(Ok(mark.clone()), &what, OnDemandObject::DateTable);
            self.read.objects.date_tables.extend(kept);
        }
        let relationships = saved.relationships.iter().filter(|one| {
            is_unknown(&one.foreign_key.table_id) || is_unknown(&one.primary_key.table_id)
        });
        for relationship in relationships {
            let what = || format!("The relationship {}", relationship.id.as_str());
            let kept = self.allowed(
                Ok(relationship.clone()),
                &what,
                OnDemandObject::Relationship,
            );
            self.read.objects.relationships.extend(kept);
        }
        let measures = saved.measures.iter().filter(|measure| {
            let mut of_file = definitions.measures.iter();
            !of_file.any(|one| same_name(measure.name.as_str(), &one.name))
        });
        for measure in measures {
            let what = || format!("The measure {}", measure.name.as_str());
            let kept = self.allowed(Ok(measure.clone()), &what, OnDemandObject::Measure);
            self.read.objects.measures.extend(kept);
        }
    }

    /// `None` for an object that can't be used, whose problem is noted.
    fn allowed<T: Clone>(
        &mut self,
        read: Translated<T>,
        what: &dyn Fn() -> String,
        into_object: fn(T) -> OnDemandObject,
    ) -> Option<T> {
        let allowed = read.and_then(|object| {
            let change = ObjectChange::Put {
                scope: ObjectScope::Workbook,
                object: into_object(object.clone()).into(),
            };
            let changes = ObjectChanges::new(vec![change]).unwrap_or_default();
            self.read
                .document
                .change_tabs_and_objects(Vec::new(), changes, MadeBy::ThisPerson)
                .map_err(|refusal| unused(what, reason(&refusal)))?;
            Ok(object)
        });
        allowed
            .map_err(|problem| self.read.problems.push(problem))
            .ok()
    }

    fn calculated_column(
        &self,
        column: &FormulaDefinition,
        position: u32,
        what: &dyn Fn() -> String,
    ) -> Translated<CalculatedColumn> {
        let table_id = self.table(&column.table, what)?.id.clone();
        let is_it =
            |one: &&CalculatedColumn| one.table_id == table_id && one.name.as_str() == column.name;
        let known = self.saved.calculated_columns.iter().find(is_it);
        let id = known.map(|one| Ok(one.id.clone()));

        Ok(CalculatedColumn {
            id: id.unwrap_or_else(|| self.new_id("calculated-column"))?,
            name: model_name(&column.name, what)?,
            formula: self.formula_from_excel(&column.formula, what)?,
            table_id,
            position,
        })
    }

    fn measure(
        &self,
        measure: &FormulaDefinition,
        position: u32,
        what: &dyn Fn() -> String,
    ) -> Translated<Measure> {
        let is_it = |one: &&Measure| same_name(one.name.as_str(), &measure.name);
        let known = self.saved.measures.iter().find(is_it);
        let id = known.map(|one| Ok(one.id.clone()));

        Ok(Measure {
            id: id.unwrap_or_else(|| self.new_id("measure"))?,
            name: model_name(&measure.name, what)?,
            table_id: self.table(&measure.table, what)?.id.clone(),
            formula: self.formula_from_excel(&measure.formula, what)?,
            position,
        })
    }

    fn relationship(
        &self,
        relationship: &RelationshipDefinition,
        what: &dyn Fn() -> String,
    ) -> Translated<Relationship> {
        let RelationshipDefinition {
            foreign_key,
            primary_key,
            is_inactive,
        } = relationship;
        let foreign = self.column(foreign_key, what)?;
        let primary = self.column(primary_key, what)?;
        let is_it = |one: &&Relationship| one.foreign_key == foreign && one.primary_key == primary;
        let known = self.saved.relationships.iter().find(is_it);
        let id = known.map(|one| Ok(one.id.clone()));

        Ok(Relationship {
            id: id.unwrap_or_else(|| self.new_id("relationship"))?,
            foreign_key: foreign,
            primary_key: primary,
            is_inactive: *is_inactive,
        })
    }

    fn date_table(
        &self,
        table: &str,
        column: &str,
        what: &dyn Fn() -> String,
    ) -> Translated<DateTable> {
        let name = ColumnName {
            table: table.to_owned(),
            column: column.to_owned(),
        };
        let found = self.column(&name, what)?;
        Ok(DateTable {
            id: found.table_id,
            column_id: found.column_id,
        })
    }

    fn hierarchy(
        &self,
        table: &str,
        hierarchy: &HierarchyDefinition,
        what: &dyn Fn() -> String,
    ) -> Translated<Hierarchy> {
        let HierarchyDefinition { name, levels } = hierarchy;
        let table_id = self.table(table, what)?.id.clone();
        let level = |column: &String| {
            let place = ColumnName {
                table: table.to_owned(),
                column: column.clone(),
            };
            Ok(self.column(&place, what)?.column_id)
        };
        let columns = levels.iter().map(level).collect::<Translated<Vec<_>>>()?;
        let is_it = |one: &&Hierarchy| one.table_id == table_id && one.name.as_str() == name;
        let known = self.saved.hierarchies.iter().find(is_it);
        let id = known.map(|one| Ok(one.id.clone()));

        Ok(Hierarchy {
            id: id.unwrap_or_else(|| self.new_id("hierarchy"))?,
            name: model_name(name, what)?,
            levels: HierarchyLevels::new(columns)
                .ok_or_else(|| unused(what, "has a column twice, or too many of them"))?,
            table_id,
        })
    }

    fn table(&self, excel_name: &str, what: &dyn Fn() -> String) -> Translated<&ModelTable> {
        let found = self.tables.iter().find(|one| one.excel_name == excel_name);
        found.ok_or_else(|| unused(what, "names a table that isn't there"))
    }

    fn column(&self, name: &ColumnName, what: &dyn Fn() -> String) -> Translated<ModelColumn> {
        let table = self.table(&name.table, what)?;
        let of_table = table.columns.iter().find(|one| one.name == name.column);
        let calculated = || {
            let mut columns = self.read.objects.calculated_columns.iter();
            let found =
                columns.find(|one| one.table_id == table.id && one.name.as_str() == name.column)?;
            ColumnId::new(found.id.as_str())
        };
        let column_id = of_table.map(|one| one.id.clone()).or_else(calculated);
        Ok(ModelColumn {
            table_id: table.id.clone(),
            column_id: column_id.ok_or_else(|| unused(what, "names a column that isn't there"))?,
        })
    }

    fn formula_from_excel(
        &self,
        formula: &str,
        what: &dyn Fn() -> String,
    ) -> Translated<DaxFormula> {
        let named = with_dax_names(&format!("={formula}"), &mut |name| {
            let table = match name {
                DaxName::Table(table) | DaxName::TableOrVariable(table) => table,
                DaxName::Column { .. } | DaxName::MeasureOrColumn(_) => return None,
            };
            let mut tables = self.tables.iter();
            let found = tables.find(|one| same_name(&one.excel_name, table))?;
            Some(found.name.clone())
        });
        checked_dax(named)
            .and_then(|text| DaxFormula::new(&text).ok_or_else(|| UNREADABLE_DAX.to_owned()))
            .map_err(|reason| unused(what, &reason))
    }

    /// An id that nothing saved and nothing read so far has.
    fn new_id(&self, kind: &str) -> Translated<ObjectId> {
        let is_free = |id: &ObjectId| {
            let known = [self.saved, &self.read.objects];
            known.iter().all(|objects| !objects.has_id(id))
        };
        let mut ids = (1_u32..).filter_map(|number| ObjectId::new(&format!("{kind}-{number}")));
        ids.find(is_free)
            .ok_or_else(|| Problem::new(ProblemCode::ModelObjectNotLoaded, "Too many objects."))
    }
}

impl ModelObjects {
    fn has_id(&self, id: &ObjectId) -> bool {
        let Self {
            relationships,
            measures,
            calculated_columns,
            // Such a mark has the id of its table.
            date_tables: _,
            hierarchies,
        } = self;
        relationships.iter().any(|one| one.id == *id)
            || measures.iter().any(|one| one.id == *id)
            || calculated_columns.iter().any(|one| one.id == *id)
            || hierarchies.iter().any(|one| one.id == *id)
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

fn model_name(name: &str, what: &dyn Fn() -> String) -> Translated<ModelName> {
    ModelName::new(name).ok_or_else(|| unused(what, "has a name that can't be used here"))
}

fn unused(what: &dyn Fn() -> String, reason: &str) -> Problem {
    let message = format!("{} {reason}, so it was left out.", what());
    Problem::new(ProblemCode::ModelObjectNotLoaded, message)
}
