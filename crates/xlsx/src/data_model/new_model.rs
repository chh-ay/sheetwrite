//! A data model on its way into a new part: its tables and columns by their places.

use std::borrow::Cow;

use sheetwrite_document::{PackedColumn, StoredColumnType};

use super::definitions::{ColumnName, Definitions, FormulaDefinition, TableDefinition};
use super::table_store::write::Role;
use crate::error::{Error, ModelFault, Result};

#[derive(Debug)]
pub struct NewModel<'a> {
    /// Its GUID, a new one for each workbook. The ids of its objects count on from it.
    pub id: u128,
    pub definitions: &'a Definitions,
    /// One for each of [`Definitions::tables`].
    pub tables: Vec<PlacedTable<'a>>,
    pub pivot_measures: &'a [PivotMeasure],
}

/// The query that loads a table.
#[derive(Debug, Clone, PartialEq, Eq)]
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
pub type RowsOf<'a> = dyn Fn(ColumnPlace) -> Result<Cow<'a, PackedColumn>> + 'a;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColumnPlace {
    pub table: usize,
    pub column: usize,
}

/// Behind the numbers of the other objects.
const FIRST_RELATIONSHIP: u64 = 1 << 32;

#[derive(Clone, Copy)]
pub(super) struct PlaceNames<'a> {
    pub(super) table: &'a str,
    pub(super) column: &'a str,
}

pub(super) struct PlacedModel<'a> {
    pub(super) id: String,
    first_id: u128,
    pub(super) tables: Vec<PlacedTable<'a>>,
    pub(super) relationships: Vec<PlacedRelationship>,
    pub(super) measures: &'a [FormulaDefinition],
    pub(super) pivot_measures: &'a [PivotMeasure],
}

/// A table whose definitions name their columns by place.
#[derive(Debug)]
pub struct PlacedTable<'a> {
    pub(super) name: &'a str,
    pub(super) columns: Vec<PlacedColumn<'a>>,
    pub(super) hierarchies: Vec<PlacedHierarchy<'a>>,
    pub(super) date_column: Option<usize>,
    pub(super) query: Option<&'a TableQuery>,
}

#[derive(Debug)]
pub(super) struct PlacedColumn<'a> {
    pub(super) name: &'a str,
    pub(super) column_type: StoredColumnType,
    pub(super) formula: Option<&'a str>,
    pub(super) role: Role,
}

#[derive(Debug)]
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

impl<'a> PlacedTable<'a> {
    /// `columns` are the names and types of all columns, also of the calculated ones.
    ///
    /// # Errors
    ///
    /// `definition` names a column that isn't there.
    pub fn new(
        definition: &'a TableDefinition,
        query: Option<&'a TableQuery>,
        columns: impl Iterator<Item = (&'a str, StoredColumnType)>,
    ) -> Result<Self> {
        let placed = columns.map(|(name, column_type)| {
            let mut calculated = definition.calculated_columns.iter();
            let formula = calculated.find(|column| column.name == name);
            PlacedColumn {
                name,
                column_type,
                formula: formula.map(|column| column.formula.as_str()),
                role: Role::Plain,
            }
        });
        let mut table = Self {
            name: &definition.name,
            columns: placed.collect(),
            hierarchies: Vec::new(),
            date_column: None,
            query,
        };
        if let Some(column) = &definition.date_column {
            let place = table.place_of(column)?;
            table.columns[place].role = Role::PrimaryKey;
            table.date_column = Some(place);
        }
        for hierarchy in &definition.hierarchies {
            let places = hierarchy.levels.iter().map(|level| table.place_of(level));
            let levels = places.collect::<Result<_>>()?;
            table.hierarchies.push(PlacedHierarchy {
                name: &hierarchy.name,
                levels,
            });
        }
        Ok(table)
    }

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
    pub(super) fn new(model: NewModel<'a>) -> Result<Self> {
        let mut tables = model.tables;
        let mut relationships = Vec::with_capacity(model.definitions.relationships.len());
        for (number, relationship) in (0_u64..).zip(&model.definitions.relationships) {
            let foreign_key = place_of(&tables, &relationship.foreign_key)?;
            let primary_key = place_of(&tables, &relationship.primary_key)?;
            tables[primary_key.table].columns[primary_key.column].role = Role::PrimaryKey;
            let foreign_role = &mut tables[foreign_key.table].columns[foreign_key.column].role;
            if *foreign_role == Role::Plain {
                *foreign_role = Role::ForeignKey;
            }

            relationships.push(PlacedRelationship {
                id: guid(id_from(model.id, FIRST_RELATIONSHIP + number)),
                foreign_key,
                primary_key,
                is_active: !relationship.is_inactive,
            });
        }

        Ok(Self {
            id: guid(model.id),
            first_id: model.id,
            tables,
            relationships,
            measures: &model.definitions.measures,
            pivot_measures: model.pivot_measures,
        })
    }

    pub(super) fn object_id(&self, number: u64) -> String {
        guid(id_from(self.first_id, number)).to_uppercase()
    }

    pub(super) fn names_of(&self, place: ColumnPlace) -> PlaceNames<'a> {
        let table = &self.tables[place.table];
        PlaceNames {
            table: table.name,
            column: table.columns[place.column].name,
        }
    }
}

/// The ids of a model's objects count on from its own, so two workbooks never share one.
fn id_from(model: u128, number: u64) -> u128 {
    let counted = u128::from(u64::MAX >> 16);
    (model & !counted) | u128::from(number)
}

fn guid(id: u128) -> String {
    let [second, third, fourth] = [80, 64, 48].map(|shift| id >> shift & 0xffff);
    let (first, last) = (id >> 96, id & 0xffff_ffff_ffff);
    format!("{first:08x}-{second:04x}-{third:04x}-{fourth:04x}-{last:012x}")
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
