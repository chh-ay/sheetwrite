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
use crate::files::xlsx::data_model::{checked_dax, ModelObjects, ModelTable};

/// Characters that the names of Excel's files inside the model can't have.
const NOT_IN_FILE_NAMES: [char; 10] = ['\\', '/', ':', '*', '?', '"', '<', '>', '|', '.'];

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
            position: _,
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
        match checked_dax(named) {
            Ok(text) => Some(text.strip_prefix('=').unwrap_or(&text).to_owned()),
            Err(reason) => {
                self.refuse(subject, &reason);
                None
            }
        }
    }
}
