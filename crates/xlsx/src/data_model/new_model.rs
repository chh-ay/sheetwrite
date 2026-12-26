//! A data model on its way into a new part: its tables and columns by their places.

use std::borrow::Cow;

use sheetwrite_document::{PackedColumn, StoredColumnType};

use super::definitions::{ColumnName, Definitions, FormulaDefinition, TableDefinition};
use super::table_store_writer::Role;
use crate::error::{Error, ModelFault, Result};

#[derive(Debug)]
pub struct NewModel<'a> {
    /// A GUID in lower case. It names the model's database.
    pub id: &'a str,
    pub definitions: &'a Definitions,
    /// One for each of [`Definitions::tables`].
    pub tables: &'a [NewTable],
    pub pivot_measures: &'a [PivotMeasure],
}

#[derive(Debug)]
pub struct NewTable {
    /// The names of all columns, also of the calculated ones, and their types.
    pub columns: Vec<(String, StoredColumnType)>,
    pub query: Option<TableQuery>,
}

/// The query that loads a table.
#[derive(Debug)]
pub struct TableQuery {
    pub name: String,
    /// The name of its connection in the workbook.
    pub connection: String,
    /// A GUID in lower case, which the connection repeats.
    pub data_source: String,
}

/// A measure that Excel makes when a pivot summarizes a column.
#[derive(Debug)]
pub struct PivotMeasure {
    pub name: String,
    pub column: ColumnName,
    pub summary: Summary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Summary {
    Sum,
    Count,
    Average,
    Min,
    Max,
}

/// The rows of the column at `column` of the table at `table`.
pub type RowsOf<'a> = dyn Fn(ColumnPlace) -> Cow<'a, PackedColumn> + 'a;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColumnPlace {
    pub table: usize,
    pub column: usize,
}

#[derive(Clone, Copy)]
pub(super) struct PlaceNames<'a> {
    pub(super) table: &'a str,
    pub(super) column: &'a str,
}

pub(super) struct PlacedModel<'a> {
    pub(super) id: &'a str,
    pub(super) tables: Vec<PlacedTable<'a>>,
    pub(super) relationships: Vec<PlacedRelationship>,
    pub(super) measures: &'a [FormulaDefinition],
    pub(super) pivot_measures: &'a [PivotMeasure],
}

pub(super) struct PlacedTable<'a> {
    pub(super) name: &'a str,
    pub(super) columns: Vec<PlacedColumn<'a>>,
    pub(super) hierarchies: Vec<PlacedHierarchy<'a>>,
    pub(super) date_column: Option<usize>,
    pub(super) query: Option<&'a TableQuery>,
}

pub(super) struct PlacedColumn<'a> {
    pub(super) name: &'a str,
    pub(super) column_type: StoredColumnType,
    pub(super) formula: Option<&'a str>,
    pub(super) role: Role,
}

pub(super) struct PlacedHierarchy<'a> {
    pub(super) name: &'a str,
    pub(super) levels: Vec<usize>,
}

pub(super) struct PlacedRelationship {
    pub(super) id: String,
    pub(super) foreign_key: ColumnPlace,
    pub(super) primary_key: ColumnPlace,
    pub(super) is_active: bool,
}

impl PlacedTable<'_> {
    /// The name of the column that numbers the rows.
    pub(super) const fn row_number(&self) -> &'static str {
        if self.query.is_some() {
            "__XL_RowNumber"
        } else {
            "RowNumber"
        }
    }

    fn place_of(&self, column: &str) -> Result<usize> {
        let place = self.columns.iter().position(|found| found.name == column);
        place.ok_or_else(|| missing(column))
    }
}

impl<'a> PlacedModel<'a> {
    /// Fails for a name that no table or column has.
    pub(super) fn new(model: &NewModel<'a>) -> Result<Self> {
        let mut tables = Vec::with_capacity(model.tables.len());
        for (definition, table) in model.definitions.tables.iter().zip(model.tables) {
            tables.push(placed_table(definition, table)?);
        }

        let mut relationships = Vec::with_capacity(model.definitions.relationships.len());
        for (number, relationship) in (1_u32..).zip(&model.definitions.relationships) {
            let foreign_key = place_of(&tables, &relationship.foreign_key)?;
            let primary_key = place_of(&tables, &relationship.primary_key)?;
            tables[primary_key.table].columns[primary_key.column].role = Role::PrimaryKey;
            let foreign_role = &mut tables[foreign_key.table].columns[foreign_key.column].role;
            if *foreign_role == Role::Plain {
                *foreign_role = Role::ForeignKey;
            }

            relationships.push(PlacedRelationship {
                id: format!("5e3e0000-0000-4000-9000-{number:012x}"),
                foreign_key,
                primary_key,
                is_active: !relationship.is_inactive,
            });
        }

        Ok(Self {
            id: model.id,
            tables,
            relationships,
            measures: &model.definitions.measures,
            pivot_measures: model.pivot_measures,
        })
    }

    pub(super) fn names_of(&self, place: ColumnPlace) -> PlaceNames<'a> {
        let table = &self.tables[place.table];
        PlaceNames {
            table: table.name,
            column: table.columns[place.column].name,
        }
    }
}

fn placed_table<'a>(
    definition: &'a TableDefinition,
    table: &'a NewTable,
) -> Result<PlacedTable<'a>> {
    let formula_of = |name: &str| {
        let mut calculated = definition.calculated_columns.iter();
        let column = calculated.find(|column| column.name == name)?;
        Some(column.formula.as_str())
    };
    let columns = table.columns.iter().map(|(name, column_type)| {
        let is_key = definition.date_column.as_ref() == Some(name);
        PlacedColumn {
            name,
            column_type: *column_type,
            formula: formula_of(name),
            role: if is_key {
                Role::PrimaryKey
            } else {
                Role::Plain
            },
        }
    });
    let mut placed = PlacedTable {
        name: &definition.name,
        columns: columns.collect(),
        hierarchies: Vec::new(),
        date_column: None,
        query: table.query.as_ref(),
    };

    if let Some(column) = &definition.date_column {
        placed.date_column = Some(placed.place_of(column)?);
    }
    for hierarchy in &definition.hierarchies {
        let places = hierarchy.levels.iter().map(|level| placed.place_of(level));
        let levels = places.collect::<Result<_>>()?;
        placed.hierarchies.push(PlacedHierarchy {
            name: &hierarchy.name,
            levels,
        });
    }
    Ok(placed)
}

fn place_of(tables: &[PlacedTable<'_>], name: &ColumnName) -> Result<ColumnPlace> {
    let place = tables.iter().position(|table| table.name == name.table);
    let table = place.ok_or_else(|| missing(&name.table))?;
    Ok(ColumnPlace {
        table,
        column: tables[table].place_of(&name.column)?,
    })
}

#[cold]
fn missing(name: &str) -> Error {
    Error::from(ModelFault::MissingFile).about(name.to_owned())
}
