//! Writes the objects of a workbook's data model with the names that they have in Excel's.

use sheetwrite_document::{
    CalculatedColumn, ColumnId, DaxFormula, Measure, ModelColumn, ObjectId, ObjectType, Problem,
    ProblemCode, ProblemObject,
};
use sheetwrite_xlsx::{
    ColumnName, Definitions, FormulaDefinition, HierarchyDefinition, RelationshipDefinition,
    TableDefinition,
};

use crate::calc::same_name;
use crate::dax::names::DaxName;
use crate::dax::with_dax_names;
use crate::files::xlsx::data_model::{checked_dax, ModelObjects, ModelTable};

/// Characters that the names of Excel's files inside the model can't have.
const NOT_IN_FILE_NAMES: [char; 10] = ['\\', '/', ':', '*', '?', '"', '<', '>', '|', '.'];

/// The model in the file's names, or everything that Excel can't hold. A part of a model could give
/// other numbers in Excel without an error, so it's all or nothing.
pub(crate) fn definitions_for_excel(
    objects: &ModelObjects,
    tables: &[ModelTable],
) -> Result<Definitions, Vec<Problem>> {
    let mut writer = ForExcel {
        tables,
        calculated_columns: &objects.calculated_columns,
        problems: Vec::new(),
    };
    writer.check_tables();
    writer.check_measure_names(&objects.measures);

    let mut definitions = Definitions::default();
    for table in tables {
        definitions.tables.push(writer.table(table, objects));
    }
    for one in &objects.relationships {
        let keys = writer
            .full_name(&one.foreign_key)
            .zip(writer.full_name(&one.primary_key));
        let subject = Subject::new(ObjectType::Relationship, &one.id, "A relationship");
        let named = keys.ok_or("names a table or a column that isn't there");
        if let Some((foreign_key, primary_key)) = writer.allowed(subject, named) {
            definitions.relationships.push(RelationshipDefinition {
                foreign_key,
                primary_key,
                is_inactive: one.is_inactive,
            });
        }
    }
    for one in &objects.measures {
        let subject = Subject::new(ObjectType::Measure, &one.id, one.name.as_str());
        let table = tables.iter().find(|table| table.id == one.table_id);
        let found = table.ok_or("belongs to a table that isn't there");
        let Some(table) = writer.allowed(subject, found) else {
            continue;
        };
        let formula = writer.formula(table, subject, &one.formula);
        definitions.measures.extend(formula);
    }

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

impl<'a> Subject<'a> {
    const fn new(object_type: ObjectType, id: &'a ObjectId, name: &'a str) -> Self {
        Self {
            object_type,
            id,
            name,
        }
    }
}

impl ForExcel<'_> {
    /// Notes why Excel can't hold an object. The error is the rest of a sentence about it.
    fn allowed<T>(
        &mut self,
        subject: Subject<'_>,
        written: Result<T, impl AsRef<str>>,
    ) -> Option<T> {
        let refuse = |reason: &dyn AsRef<str>| {
            let (name, reason) = (subject.name, reason.as_ref());
            let message = format!("{name} {reason}, so Excel's data model can't hold it.");
            Problem::new(ProblemCode::ModelNotWritten, message).about(ProblemObject {
                object_type: subject.object_type,
                id: subject.id.clone(),
                name: Some(name.to_owned()),
            })
        };
        written
            .map_err(|reason| self.problems.push(refuse(&reason)))
            .ok()
    }

    fn refuse_if(&mut self, is_refused: bool, subject: Subject<'_>, reason: &str) {
        self.allowed(subject, if is_refused { Err(reason) } else { Ok(()) });
    }

    fn check_tables(&mut self) {
        let tables = self.tables;
        for (index, table) in tables.iter().enumerate() {
            let subject = Subject::new(ObjectType::Table, &table.id, &table.excel_name);
            self.check_name(subject);
            let mut before = tables[..index].iter();
            let is_taken = before.any(|one| same_name(&one.excel_name, &table.excel_name));
            self.refuse_if(is_taken, subject, "has the name of another table");
            for column in &table.columns {
                self.check_name(Subject {
                    name: &column.name,
                    ..subject
                });
            }
        }
    }

    fn check_name(&mut self, subject: Subject<'_>) {
        let is_refused = subject.name.contains(|character: char| {
            character.is_control() || NOT_IN_FILE_NAMES.contains(&character)
        });
        self.refuse_if(
            is_refused,
            subject,
            "has a character that Excel doesn't take there",
        );
    }

    /// Excel says that the whole model is damaged if a measure has the name of a column. The
    /// document's rules know only the names of the calculated ones.
    fn check_measure_names(&mut self, measures: &[Measure]) {
        for measure in measures {
            let name = measure.name.as_str();
            let mut columns = self.tables.iter().flat_map(|table| &table.columns);
            let is_column = columns.any(|one| same_name(&one.name, name));
            let subject = Subject::new(ObjectType::Measure, &measure.id, name);
            self.refuse_if(is_column, subject, "is also the name of a column");
        }
    }

    fn table(&mut self, table: &ModelTable, objects: &ModelObjects) -> TableDefinition {
        let mut definition = TableDefinition {
            name: table.excel_name.clone(),
            ..TableDefinition::default()
        };
        // They are in the order of their positions.
        for one in &objects.calculated_columns {
            if one.table_id == table.id {
                let name = one.name.as_str();
                let subject = Subject::new(ObjectType::CalculatedColumn, &one.id, name);
                self.check_name(subject);
                let formula = self.formula(table, subject, &one.formula);
                definition.calculated_columns.extend(formula);
            }
        }
        if let Some(mark) = objects.date_tables.iter().find(|one| one.id == table.id) {
            let subject = Subject::new(ObjectType::DateTable, &mark.id, &table.excel_name);
            let column = self.column_name(table, &mark.column_id);
            let named = column.ok_or("is marked by a column that isn't there");
            definition.date_column = self.allowed(subject, named);
        }
        for one in &objects.hierarchies {
            if one.table_id != table.id {
                continue;
            }
            let name = one.name.as_str();
            let subject = Subject::new(ObjectType::Hierarchy, &one.id, name);
            self.check_name(subject);
            // A level whose column is gone is skipped, as everywhere.
            let levels = one.levels.as_slice().iter();
            let levels: Vec<String> = levels
                .filter_map(|level| self.column_name(table, level))
                .collect();
            // Excel lists the levels between dollar signs.
            let has_dollar = name.contains('$') || levels.iter().any(|one| one.contains('$'));
            let reason = "has a dollar sign in its name or in a level's";
            self.refuse_if(has_dollar, subject, reason);
            if !levels.is_empty() {
                definition.hierarchies.push(HierarchyDefinition {
                    name: name.to_owned(),
                    levels,
                });
            }
        }
        definition
    }

    fn full_name(&self, column: &ModelColumn) -> Option<ColumnName> {
        let mut tables = self.tables.iter();
        let table = tables.find(|table| table.id == column.table_id)?;
        Some(ColumnName {
            table: table.excel_name.clone(),
            column: self.column_name(table, &column.column_id)?,
        })
    }

    fn column_name(&self, table: &ModelTable, id: &ColumnId) -> Option<String> {
        if let Some(column) = table.columns.iter().find(|column| column.id == *id) {
            return Some(column.name.clone());
        }
        let mut columns = self.calculated_columns.iter();
        let found =
            columns.find(|one| one.table_id == table.id && one.id.as_str() == id.as_str())?;
        Some(found.name.as_str().to_owned())
    }

    /// A measure or a calculated column of `table`.
    fn formula(
        &mut self,
        table: &ModelTable,
        subject: Subject<'_>,
        formula: &DaxFormula,
    ) -> Option<FormulaDefinition> {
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

        let written = match unknown {
            Some(missing) => Err(format!("names {missing}, which isn't a table")),
            None => checked_dax(named),
        };
        let text = self.allowed(subject, written)?;
        Some(FormulaDefinition {
            table: table.excel_name.clone(),
            name: subject.name.to_owned(),
            formula: text.strip_prefix('=').unwrap_or(&text).to_owned(),
        })
    }
}
