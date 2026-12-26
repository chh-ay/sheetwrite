//! Between the data model of a workbook, whose objects name tables and columns by id, and that of an
//! Excel file, which has only names. Only the engine can do it, because the names stand in DAX, too.

use sheetwrite_document::{
    CalculatedColumn, ColumnId, DateTable, DaxFormula, Hierarchy, HierarchyLevels, Measure,
    ModelColumn, ModelName, ObjectId, ObjectType, Problem, ProblemCode, ProblemObject,
    Relationship,
};
use sheetwrite_xlsx::{
    ColumnName, Definitions, FormulaDefinition, HierarchyDefinition, RelationshipDefinition,
    TableDefinition,
};

use crate::calc::same_name;
use crate::dax::names::DaxName;
use crate::dax::{check_dax_syntax, with_dax_names};

/// A table of the model: one on a sheet, or one that only the model holds.
#[derive(Debug, Clone)]
pub(crate) struct ModelTable {
    pub(crate) id: ObjectId,
    /// What formulas here call it.
    pub(crate) name: String,
    /// What Excel's model calls it. A query that fills a table on a sheet has a name of its own.
    pub(crate) excel_name: String,
    /// Without the calculated ones.
    pub(crate) columns: Vec<TableColumn>,
}

#[derive(Debug, Clone)]
pub(crate) struct TableColumn {
    pub(crate) id: ColumnId,
    pub(crate) name: String,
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

/// Characters that the names of Excel's files inside the model can't have.
const NOT_IN_FILE_NAMES: [char; 10] = ['\\', '/', ':', '*', '?', '"', '<', '>', '|', '.'];

type Translated<T> = Result<T, Problem>;

struct FromExcel<'a> {
    tables: &'a [ModelTable],
    /// What this program saved beside Excel's model: from here an object has its old id.
    saved: &'a ModelObjects,
    objects: ModelObjects,
    problems: Vec<Problem>,
}

/// The objects of a file, and what can't be used of it. Such an object costs only itself.
pub(crate) fn objects_from_excel(
    definitions: &Definitions,
    tables: &[ModelTable],
    saved: &ModelObjects,
) -> (ModelObjects, Vec<Problem>) {
    let mut reader = FromExcel {
        tables,
        saved,
        objects: ModelObjects::default(),
        problems: Vec::new(),
    };
    reader.read(definitions);
    (reader.objects, reader.problems)
}

impl FromExcel<'_> {
    fn read(&mut self, definitions: &Definitions) {
        // Hierarchies can name calculated columns, so those come first.
        for table in &definitions.tables {
            for (position, column) in (0..).zip(&table.calculated_columns) {
                let read = self.calculated_column(column, position);
                self.keep(read, |objects| &mut objects.calculated_columns);
            }
        }

        for table in &definitions.tables {
            for hierarchy in &table.hierarchies {
                let read = self.hierarchy(&table.name, hierarchy);
                self.keep(read, |objects| &mut objects.hierarchies);
            }
            if let Some(column) = &table.date_column {
                let read = self.date_table(&table.name, column);
                self.keep(read, |objects| &mut objects.date_tables);
            }
        }
        for relationship in &definitions.relationships {
            let read = self.relationship(relationship);
            self.keep(read, |objects| &mut objects.relationships);
        }
        for measure in &definitions.measures {
            let read = self.measure(measure);
            self.keep(read, |objects| &mut objects.measures);
        }
    }

    fn keep<T>(&mut self, read: Translated<T>, list: fn(&mut ModelObjects) -> &mut Vec<T>) {
        match read {
            Ok(object) => list(&mut self.objects).push(object),
            Err(problem) => self.problems.push(problem),
        }
    }

    fn calculated_column(
        &self,
        column: &FormulaDefinition,
        position: u32,
    ) -> Translated<CalculatedColumn> {
        let what = || format!("The calculated column {}[{}]", column.table, column.name);
        let table_id = self.table(&column.table, &what)?.id.clone();
        let is_it =
            |one: &&CalculatedColumn| one.table_id == table_id && one.name.as_str() == column.name;
        let known = self.saved.calculated_columns.iter().find(is_it);
        let id = known.map(|one| Ok(one.id.clone()));

        Ok(CalculatedColumn {
            id: id.unwrap_or_else(|| self.new_id("calculated-column"))?,
            name: model_name(&column.name, &what)?,
            formula: self.formula_from_excel(&column.formula, &what)?,
            table_id,
            position,
        })
    }

    fn measure(&self, measure: &FormulaDefinition) -> Translated<Measure> {
        let what = || format!("The measure {}", measure.name);
        let is_it = |one: &&Measure| same_name(one.name.as_str(), &measure.name);
        let known = self.saved.measures.iter().find(is_it);
        let id = known.map(|one| Ok(one.id.clone()));

        Ok(Measure {
            id: id.unwrap_or_else(|| self.new_id("measure"))?,
            name: model_name(&measure.name, &what)?,
            table_id: self.table(&measure.table, &what)?.id.clone(),
            formula: self.formula_from_excel(&measure.formula, &what)?,
        })
    }

    fn relationship(&self, relationship: &RelationshipDefinition) -> Translated<Relationship> {
        let RelationshipDefinition {
            foreign_key,
            primary_key,
            is_inactive,
        } = relationship;
        let what = || {
            format!(
                "The relationship from {}[{}] to {}[{}]",
                foreign_key.table, foreign_key.column, primary_key.table, primary_key.column
            )
        };
        let foreign = self.column(foreign_key, &what)?;
        let primary = self.column(primary_key, &what)?;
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

    fn date_table(&self, table: &str, column: &str) -> Translated<DateTable> {
        let what = || format!("The mark of the date table {table}");
        let name = ColumnName {
            table: table.to_owned(),
            column: column.to_owned(),
        };
        let found = self.column(&name, &what)?;
        Ok(DateTable {
            id: found.table_id,
            column_id: found.column_id,
        })
    }

    fn hierarchy(&self, table: &str, hierarchy: &HierarchyDefinition) -> Translated<Hierarchy> {
        let HierarchyDefinition { name, levels } = hierarchy;
        let what = || format!("The hierarchy {table}[{name}]");
        let table_id = self.table(table, &what)?.id.clone();
        let level = |column: &String| {
            let place = ColumnName {
                table: table.to_owned(),
                column: column.clone(),
            };
            Ok(self.column(&place, &what)?.column_id)
        };
        let columns = levels.iter().map(level).collect::<Translated<Vec<_>>>()?;
        let is_it = |one: &&Hierarchy| one.table_id == table_id && one.name.as_str() == name;
        let known = self.saved.hierarchies.iter().find(is_it);
        let id = known.map(|one| Ok(one.id.clone()));

        Ok(Hierarchy {
            id: id.unwrap_or_else(|| self.new_id("hierarchy"))?,
            name: model_name(name, &what)?,
            levels: HierarchyLevels::new(columns)
                .ok_or_else(|| unused(&what, "has a column twice, or too many of them"))?,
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
            let mut columns = self.objects.calculated_columns.iter();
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
            let found = self.tables.iter();
            let mut found = found.filter(|one| same_name(&one.excel_name, table));
            found.next().map(|one| one.name.clone())
        });
        let readable = named.filter(|text| check_dax_syntax(text) == Some(true));
        readable
            .and_then(|text| DaxFormula::new(&text))
            .ok_or_else(|| unused(what, "has a formula that can't be calculated here"))
    }

    /// An id that nothing saved and nothing read so far has.
    fn new_id(&self, kind: &str) -> Translated<ObjectId> {
        let is_free = |id: &ObjectId| {
            let known = [self.saved, &self.objects];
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

fn model_name(name: &str, what: &dyn Fn() -> String) -> Translated<ModelName> {
    ModelName::new(name).ok_or_else(|| unused(what, "has a name that can't be used here"))
}

fn unused(what: &dyn Fn() -> String, reason: &str) -> Problem {
    let message = format!("{} {reason}, so it was left out.", what());
    Problem::new(ProblemCode::ModelObjectNotLoaded, message)
}

/// The model in the file's names, or everything that Excel can't hold. A part of a model could give
/// other numbers in Excel without an error, so it's all or nothing.
pub(crate) fn definitions_for_excel(
    objects: &ModelObjects,
    tables: &[ModelTable],
) -> Result<Definitions, Vec<Problem>> {
    let ModelObjects {
        relationships,
        measures,
        calculated_columns,
        date_tables,
        hierarchies,
    } = objects;
    let mut writer = ForExcel {
        tables,
        calculated_columns,
        problems: Vec::new(),
    };
    writer.check_tables();
    writer.check_measure_names(measures);

    let definitions = Definitions {
        tables: tables
            .iter()
            .map(|table| writer.table(table, date_tables, hierarchies))
            .collect(),
        relationships: relationships
            .iter()
            .filter_map(|one| writer.relationship(one))
            .collect(),
        measures: measures
            .iter()
            .filter_map(|one| writer.measure(one))
            .collect(),
    };
    if writer.problems.is_empty() {
        Ok(definitions)
    } else {
        Err(writer.problems)
    }
}

struct ForExcel<'a> {
    tables: &'a [ModelTable],
    calculated_columns: &'a [CalculatedColumn],
    problems: Vec<Problem>,
}

/// An object that a problem is about.
#[derive(Clone, Copy)]
struct Subject<'a> {
    object_type: ObjectType,
    id: &'a ObjectId,
    name: &'a str,
}

impl ForExcel<'_> {
    fn refuse(&mut self, subject: Subject<'_>, reason: &str) {
        let Subject {
            object_type,
            id,
            name,
        } = subject;
        let message = format!("{name} {reason}, so Excel's data model can't hold it.");
        let object = ProblemObject {
            object_type,
            id: id.clone(),
            name: Some(name.to_owned()),
        };
        self.problems
            .push(Problem::new(ProblemCode::ModelNotWritten, message).about(object));
    }

    fn check_tables(&mut self) {
        let tables = self.tables;
        for (index, table) in tables.iter().enumerate() {
            let subject = Subject {
                object_type: ObjectType::Table,
                id: &table.id,
                name: &table.excel_name,
            };
            self.check_name(subject);
            let mut before = tables[..index].iter();
            if before.any(|one| same_name(&one.excel_name, &table.excel_name)) {
                self.refuse(subject, "has the name of another table");
            }

            for column in &table.columns {
                self.check_name(Subject {
                    name: &column.name,
                    ..subject
                });
            }
        }
    }

    fn check_name(&mut self, subject: Subject<'_>) {
        let is_refused =
            |character: char| character.is_control() || NOT_IN_FILE_NAMES.contains(&character);
        if subject.name.contains(is_refused) {
            self.refuse(subject, "has a character that Excel doesn't take there");
        }
    }

    /// Excel says that the whole model is damaged if a measure has the name of a column.
    fn check_measure_names(&mut self, measures: &[Measure]) {
        for (index, measure) in measures.iter().enumerate() {
            let name = measure.name.as_str();
            let subject = Subject {
                object_type: ObjectType::Measure,
                id: &measure.id,
                name,
            };
            let mut columns = self.tables.iter().flat_map(|table| &table.columns);
            let mut calculated = self.calculated_columns.iter();
            let is_column = columns.any(|one| same_name(&one.name, name))
                || calculated.any(|one| same_name(one.name.as_str(), name));
            if is_column {
                self.refuse(subject, "is also the name of a column");
            }
            let mut before = measures[..index].iter();
            if before.any(|one| same_name(one.name.as_str(), name)) {
                self.refuse(subject, "is also the name of another measure");
            }
        }
    }

    fn table(
        &mut self,
        table: &ModelTable,
        date_tables: &[DateTable],
        hierarchies: &[Hierarchy],
    ) -> TableDefinition {
        let mut own: Vec<_> = self
            .calculated_columns
            .iter()
            .filter(|column| column.table_id == table.id)
            .collect();
        own.sort_by_key(|column| column.position);
        let calculated_columns = own.into_iter();
        let calculated_columns = calculated_columns
            .filter_map(|column| self.calculated_column(column, table))
            .collect();

        let mut date_column = None;
        for DateTable { id, column_id } in date_tables {
            if *id == table.id {
                date_column = self.column_name(table, column_id);
                if date_column.is_none() {
                    let subject = Subject {
                        object_type: ObjectType::DateTable,
                        id,
                        name: &table.excel_name,
                    };
                    self.refuse(subject, "is marked by a column that isn't there");
                }
            }
        }
        let hierarchies = hierarchies.iter();
        TableDefinition {
            name: table.excel_name.clone(),
            calculated_columns,
            hierarchies: hierarchies
                .filter_map(|one| self.hierarchy(one, table))
                .collect(),
            date_column,
        }
    }

    fn calculated_column(
        &mut self,
        column: &CalculatedColumn,
        table: &ModelTable,
    ) -> Option<FormulaDefinition> {
        let CalculatedColumn {
            id,
            name,
            table_id: _,
            formula,
            position: _,
        } = column;
        let subject = Subject {
            object_type: ObjectType::CalculatedColumn,
            id,
            name: name.as_str(),
        };
        self.check_name(subject);
        Some(FormulaDefinition {
            table: table.excel_name.clone(),
            name: name.as_str().to_owned(),
            formula: self.formula_for_excel(formula, subject)?,
        })
    }

    fn measure(&mut self, measure: &Measure) -> Option<FormulaDefinition> {
        let Measure {
            id,
            name,
            table_id,
            formula,
        } = measure;
        let subject = Subject {
            object_type: ObjectType::Measure,
            id,
            name: name.as_str(),
        };
        let Some(table) = self.tables.iter().find(|table| table.id == *table_id) else {
            self.refuse(subject, "belongs to a table that isn't there");
            return None;
        };

        Some(FormulaDefinition {
            table: table.excel_name.clone(),
            name: name.as_str().to_owned(),
            formula: self.formula_for_excel(formula, subject)?,
        })
    }

    fn relationship(&mut self, relationship: &Relationship) -> Option<RelationshipDefinition> {
        let Relationship {
            id,
            foreign_key,
            primary_key,
            is_inactive,
        } = relationship;
        let keys = self.full_name(foreign_key).zip(self.full_name(primary_key));
        let Some((foreign_name, primary_name)) = keys else {
            let subject = Subject {
                object_type: ObjectType::Relationship,
                id,
                name: "A relationship",
            };
            self.refuse(subject, "names a table or a column that isn't there");
            return None;
        };

        Some(RelationshipDefinition {
            foreign_key: foreign_name,
            primary_key: primary_name,
            is_inactive: *is_inactive,
        })
    }

    /// A level whose column is gone is skipped, as everywhere.
    fn hierarchy(
        &mut self,
        hierarchy: &Hierarchy,
        table: &ModelTable,
    ) -> Option<HierarchyDefinition> {
        let Hierarchy {
            id,
            name,
            table_id,
            levels,
        } = hierarchy;
        if *table_id != table.id {
            return None;
        }

        let subject = Subject {
            object_type: ObjectType::Hierarchy,
            id,
            name: name.as_str(),
        };
        self.check_name(subject);
        let columns = levels.as_slice().iter();
        let columns: Vec<String> = columns
            .filter_map(|level| self.column_name(table, level))
            .collect();
        // Excel lists the levels between dollar signs.
        if name.as_str().contains('$') || columns.iter().any(|column| column.contains('$')) {
            self.refuse(subject, "has a dollar sign in its name or in a level's");
        }
        (!columns.is_empty()).then(|| HierarchyDefinition {
            name: name.as_str().to_owned(),
            levels: columns,
        })
    }

    fn full_name(&self, column: &ModelColumn) -> Option<ColumnName> {
        let ModelColumn {
            table_id,
            column_id,
        } = column;
        let table = self.tables.iter().find(|table| table.id == *table_id)?;
        Some(ColumnName {
            table: table.excel_name.clone(),
            column: self.column_name(table, column_id)?,
        })
    }

    fn column_name(&self, table: &ModelTable, id: &ColumnId) -> Option<String> {
        let of_table = table.columns.iter().find(|column| column.id == *id);
        let calculated = || {
            let mut columns = self.calculated_columns.iter();
            let found = columns
                .find(|column| column.table_id == table.id && column.id.as_str() == id.as_str())?;
            Some(found.name.as_str().to_owned())
        };
        of_table
            .map(|column| column.name.clone())
            .or_else(calculated)
    }

    fn formula_for_excel(&mut self, formula: &DaxFormula, subject: Subject<'_>) -> Option<String> {
        let mut unknown = None;
        let named = with_dax_names(formula.as_str(), &mut |name| {
            // A word that no table has can be a variable.
            let (table, is_sure) = match name {
                DaxName::Table(table) => (table, true),
                DaxName::TableOrVariable(table) => (table, false),
                DaxName::Column { .. } | DaxName::MeasureOrColumn(_) => return None,
            };
            let found = self.tables.iter().find(|one| same_name(&one.name, table));
            if found.is_none() && is_sure {
                unknown = Some(table.to_owned());
            }
            found.map(|one| one.excel_name.clone())
        });

        if let Some(table) = unknown {
            self.refuse(subject, &format!("names {table}, which isn't a table"));
            return None;
        }
        let readable = named.filter(|text| check_dax_syntax(text) == Some(true));
        let written = readable.as_deref().and_then(|text| text.strip_prefix('='));
        if written.is_none() {
            self.refuse(subject, "has a formula that DAX can't read");
        }
        written.map(str::to_owned)
    }
}

#[cfg(test)]
mod tests;
