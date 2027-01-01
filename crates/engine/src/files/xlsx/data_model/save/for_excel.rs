//! Writes the objects of a workbook's data model with the names that they have in Excel's.

use sheetwrite_document::{
    CalculatedColumn, ColumnId, DateTable, DaxFormula, Hierarchy, Measure, ModelColumn, ObjectId,
    ObjectType, Problem, ProblemCode, ProblemObject, Relationship,
};
use sheetwrite_xlsx::{
    ColumnName, Definitions, FormulaDefinition, HierarchyDefinition, RelationshipDefinition,
    TableDefinition,
};

use crate::calc::same_name;
use crate::dax::names::DaxName;
use crate::dax::with_dax_names;
use crate::files::xlsx::data_model::objects::{calculated_column, ModelObject};
use crate::files::xlsx::data_model::{checked_dax, ModelTable};

/// Characters that the names of Excel's files inside the model can't have.
const NOT_IN_FILE_NAMES: [char; 10] = ['\\', '/', ':', '*', '?', '"', '<', '>', '|', '.'];

/// The model in the file's names, or everything that Excel can't hold. A part of a model could give
/// other numbers in Excel without an error, so it's all or nothing.
pub(in crate::files::xlsx::data_model) fn definitions_for_excel(
    objects: &[ModelObject<'_>],
    tables: &[ModelTable],
) -> Result<Definitions, Vec<Problem>> {
    let named = tables.iter().map(|table| TableDefinition {
        name: table.excel_name.clone(),
        ..TableDefinition::default()
    });
    let mut writer = ForExcel {
        tables,
        objects,
        written: Definitions {
            tables: named.collect(),
            ..Definitions::default()
        },
        problems: Vec::new(),
    };
    writer.check_tables();
    for object in objects {
        match object {
            ModelObject::CalculatedColumn(one) => writer.calculated_column(one),
            ModelObject::Hierarchy(one) => writer.hierarchy(one),
            ModelObject::DateTable(one) => writer.date_table(one),
            ModelObject::Relationship(one) => writer.relationship(one),
            ModelObject::Measure(one) => writer.measure(one),
        }
    }

    if writer.problems.is_empty() {
        Ok(writer.written)
    } else {
        Err(writer.problems)
    }
}

struct ForExcel<'a> {
    tables: &'a [ModelTable],
    objects: &'a [ModelObject<'a>],
    written: Definitions,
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

impl<'a> ForExcel<'a> {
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

    /// With its place. `None` for a table that Excel doesn't get, which is told by itself.
    fn table(&self, id: &ObjectId) -> Option<(usize, &'a ModelTable)> {
        let mut tables = self.tables.iter().enumerate();
        tables.find(|(_, table)| table.id == *id)
    }

    fn calculated_column(&mut self, one: &CalculatedColumn) {
        let Some((place, table)) = self.table(&one.table_id) else {
            return;
        };
        let subject = Subject::new(ObjectType::CalculatedColumn, &one.id, one.name.as_str());
        self.check_name(subject);
        let formula = self.formula(table, subject, &one.formula);
        self.written.tables[place]
            .calculated_columns
            .extend(formula);
    }

    fn hierarchy(&mut self, one: &Hierarchy) {
        let Some((place, table)) = self.table(&one.table_id) else {
            return;
        };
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
            let hierarchies = &mut self.written.tables[place].hierarchies;
            hierarchies.push(HierarchyDefinition {
                name: name.to_owned(),
                levels,
            });
        }
    }

    fn date_table(&mut self, one: &DateTable) {
        let Some((place, table)) = self.table(&one.id) else {
            return;
        };
        let subject = Subject::new(ObjectType::DateTable, &one.id, &table.excel_name);
        let column = self.column_name(table, &one.column_id);
        let named = column.ok_or("is marked by a column that isn't there");
        self.written.tables[place].date_column = self.allowed(subject, named);
    }

    fn relationship(&mut self, one: &Relationship) {
        let keys = self
            .full_name(&one.foreign_key)
            .zip(self.full_name(&one.primary_key));
        let subject = Subject::new(ObjectType::Relationship, &one.id, "A relationship");
        let named = keys.ok_or("names a table or a column that isn't there");
        if let Some((foreign_key, primary_key)) = self.allowed(subject, named) {
            self.written.relationships.push(RelationshipDefinition {
                foreign_key,
                primary_key,
                is_inactive: one.is_inactive,
            });
        }
    }

    /// Excel says that the whole model is damaged if a measure has the name of a column. The
    /// document's rules know only the names of the calculated ones.
    fn measure(&mut self, one: &Measure) {
        let name = one.name.as_str();
        let subject = Subject::new(ObjectType::Measure, &one.id, name);
        let mut columns = self.tables.iter().flat_map(|table| &table.columns);
        let is_column = columns.any(|column| same_name(&column.name, name));
        self.refuse_if(is_column, subject, "is also the name of a column");

        let found = self.table(&one.table_id);
        let found = found.ok_or("belongs to a table that isn't there");
        if let Some((_, table)) = self.allowed(subject, found) {
            let formula = self.formula(table, subject, &one.formula);
            self.written.measures.extend(formula);
        }
    }

    fn full_name(&self, column: &ModelColumn) -> Option<ColumnName> {
        let (_, table) = self.table(&column.table_id)?;
        Some(ColumnName {
            table: table.excel_name.clone(),
            column: self.column_name(table, &column.column_id)?,
        })
    }

    fn column_name(&self, table: &ModelTable, id: &ColumnId) -> Option<String> {
        if let Some(column) = table.columns.iter().find(|column| column.id == *id) {
            return Some(column.name.clone());
        }
        let objects = self.objects.iter().copied();
        let found = calculated_column(objects, &table.id, |one| one.id.as_str() == id.as_str())?;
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
