//! A new data model for an Excel file, made of the document's objects, the rows on the sheets, and
//! what the old model has that nobody here can read.

use std::borrow::Cow;
use std::cell::RefCell;
use std::hash::{Hash, Hasher};

use rustc_hash::FxHasher;
use sheetwrite_document::{
    ChangeError, Document, PackedColumn, Problem, ProblemCode, StoredColumnType,
};
pub use sheetwrite_xlsx::{BuiltModel, PivotMeasure, Summary, TableQuery};
use sheetwrite_xlsx::{
    ColumnName, ColumnPlace, Definitions, Error, FormulaDefinition, ModelReader, NewModel,
    NewTable, RelationshipDefinition, TableDefinition, TableLayout, TableSource,
};

use self::for_excel::definitions_for_excel;
use self::model_rows::RawColumn;
pub use self::model_rows::{ModelRows, WantedTable};
pub use self::old_model::OldModel;
use self::old_model::OldTable;
use super::from_excel::read_model;
use super::{ModelObjects, ModelTable};
use crate::calc::same_name;
use crate::families::{is_loaded, is_resident, Module};

pub(super) mod for_excel;
mod model_rows;
mod old_model;

/// A new model whose names and types are decided. Its rows are packed by [`Self::build`].
#[derive(Debug)]
pub struct PlannedModel {
    pub definitions: Definitions,
    pub tables: Vec<PlannedTable>,
    /// What the old model has and this one hasn't.
    pub losses: Vec<String>,
    old: Option<RefCell<ModelReader<Vec<u8>>>>,
    old_layouts: Vec<TableLayout>,
}

#[derive(Debug)]
pub struct PlannedTable {
    /// Absent for a table that only the old model has.
    pub id: Option<String>,
    pub name: String,
    pub query: Option<TableQuery>,
    pub columns: Vec<PlannedColumn>,
}

#[derive(Debug)]
pub struct PlannedColumn {
    pub id: Option<String>,
    pub name: String,
    pub column_type: StoredColumnType,
    rows: Rows,
}

#[derive(Debug)]
enum Rows {
    Raw(RawColumn),
    Packed(PackedColumn),
    /// The places of the table and the column in the old model.
    Old(usize, usize),
}

/// Excel can't hold the model. Each problem says why.
type Refused = Vec<Problem>;

/// `changes` has the model's objects as changes. `written_queries` are the queries that the file
/// will have. `None` while the code for the objects isn't loaded.
///
/// # Errors
///
/// `changes` break a rule of the document.
pub fn plan_model(
    tables: Vec<ModelTable>,
    changes: &str,
    rows: ModelRows,
    old: Option<OldModel>,
    written_queries: &[String],
) -> Option<Result<Result<PlannedModel, Refused>, ChangeError>> {
    if !is_loaded(Module::Objects) || !is_resident(Module::Dax) {
        return None;
    }

    let mut document = Document::default();
    Some(document.change_from_json(changes).map(|_| {
        let objects = ModelObjects::of(&document);
        plan(tables, &objects, rows, old, written_queries)
    }))
}

fn refused(message: String) -> Refused {
    vec![Problem::new(ProblemCode::ModelNotWritten, message)]
}

fn plan(
    saved: Vec<ModelTable>,
    objects: &ModelObjects,
    mut rows: ModelRows,
    old: Option<OldModel>,
    written_queries: &[String],
) -> Result<PlannedModel, Refused> {
    let is_written = |query: &TableQuery| written_queries.contains(&query.name);
    let old_source = |place: usize| Some(&old.as_ref()?.tables[place].known.source);
    let mut losses = Vec::new();
    let mut tables = Vec::new();
    let mut models = Vec::new();
    for table in saved {
        let place = old.as_ref().and_then(|old| old.table(&table.excel_name));
        let layout = place.and_then(|place| Some(&old.as_ref()?.tables[place].layout));
        let source = place.and_then(old_source);
        let before = match source {
            Some(TableSource::Query(query)) => Some(query),
            Some(TableSource::Sheet | TableSource::Other) | None => None,
        };
        let query = before.filter(|query| is_written(query)).cloned();
        let id = table.id.as_str().to_owned();
        let has_rows = table.columns.iter().any(|column| {
            let ids = (id.clone(), column.id.as_str().to_owned());
            rows.columns.contains_key(&ids)
        });
        // As in Excel, a table whose sheet is deleted keeps the rows that the model has.
        if !has_rows && query.is_none() && source != Some(&TableSource::Sheet) {
            losses.push(match before {
                Some(before) => format!(
                    "The table {}, whose query {} is no longer in the workbook",
                    table.name, before.name
                ),
                None => format!("The table {}, which isn't loaded by a query", table.name),
            });
            continue;
        }
        if let (Some(before), None) = (before, &query) {
            losses.push(format!(
                "The query {} of the table {}",
                before.name, table.name
            ));
        }

        let mut columns = Vec::with_capacity(table.columns.len());
        for column in &table.columns {
            let ids = (id.clone(), column.id.as_str().to_owned());
            let found = layout.and_then(|layout| {
                let mut columns = layout.columns().enumerate();
                columns.find(|(_, (name, _))| same_name(name, &column.name))
            });
            let raw = rows.columns.remove(&ids);
            let (rows, column_type) = match (raw, found, place) {
                (Some(raw), found, _) => {
                    let known = found.map(|(_, (_, column_type))| column_type);
                    let known = known.filter(|known| raw.fits(*known));
                    let column_type = known.unwrap_or_else(|| raw.own_type());
                    (Rows::Raw(raw), column_type)
                }
                (None, Some((index, (_, column_type))), Some(place)) => {
                    (Rows::Old(place, index), column_type)
                }
                (None, _, _) => {
                    let message = format!(
                        "The rows of {}[{}] aren't there, so Excel gets no data model.",
                        table.name, column.name
                    );
                    return Err(refused(message));
                }
            };
            columns.push(PlannedColumn {
                id: Some(column.id.as_str().to_owned()),
                name: column.name.clone(),
                column_type,
                rows,
            });
        }
        tables.push(PlannedTable {
            id: Some(id),
            name: table.excel_name.clone(),
            query,
            columns,
        });
        models.push(table);
    }
    if tables.is_empty() {
        return Err(refused(
            "The data model has no table that Excel can load.".to_owned(),
        ));
    }

    let mut definitions = definitions_for_excel(objects, &models)?;
    add_calculated_columns(&mut tables, &definitions, objects, &models, &mut rows)?;
    if let Some(old) = &old {
        add_old_tables(
            old,
            written_queries,
            &mut tables,
            &mut definitions,
            &mut losses,
        );
        let unread = read_model(&old.definitions, &models, objects).unread;
        add_unread(unread, &tables, &mut definitions, &mut losses);
        losses.extend(old.left_out.iter().cloned());
    }
    check_keys(&mut tables, &definitions)?;
    losses.extend(tables.iter().flat_map(PlannedTable::lost_types));
    for column in tables.iter_mut().flat_map(|table| &mut table.columns) {
        column.pack()?;
    }

    let (old, old_layouts) = match old {
        Some(old) => {
            let layouts = old.tables.into_iter().map(|table| table.layout);
            (Some(RefCell::new(old.reader)), layouts.collect())
        }
        None => (None, Vec::new()),
    };
    Ok(PlannedModel {
        definitions,
        tables,
        losses,
        old,
        old_layouts,
    })
}

fn add_calculated_columns(
    tables: &mut [PlannedTable],
    definitions: &Definitions,
    objects: &ModelObjects,
    models: &[ModelTable],
    rows: &mut ModelRows,
) -> Result<(), Refused> {
    for ((table, model), definition) in tables.iter_mut().zip(models).zip(&definitions.tables) {
        for column in &definition.calculated_columns {
            let mut known = objects.calculated_columns.iter();
            let object = known
                .find(|one| one.table_id == model.id && one.name.as_str() == column.name)
                .map(|one| one.id.as_str().to_owned());
            let ids = (
                model.id.as_str().to_owned(),
                object.clone().unwrap_or_default(),
            );
            let raw = rows.columns.remove(&ids).ok_or_else(|| {
                refused(format!(
                    "The calculated column {}[{}] has no values, so Excel gets no data model.",
                    column.table, column.name
                ))
            })?;
            table.columns.push(PlannedColumn {
                id: object,
                name: column.name.clone(),
                column_type: raw.own_type(),
                rows: Rows::Raw(raw),
            });
        }
    }
    Ok(())
}

/// Tables that a query loads stay, even if nothing on a sheet shows them any more.
fn add_old_tables(
    old: &OldModel,
    written_queries: &[String],
    tables: &mut Vec<PlannedTable>,
    definitions: &mut Definitions,
    losses: &mut Vec<String>,
) {
    for (place, OldTable { known, layout }) in old.tables.iter().enumerate() {
        if tables
            .iter()
            .any(|table| same_name(&table.name, &known.name))
        {
            continue;
        }
        let query = match &known.source {
            TableSource::Query(query) if written_queries.contains(&query.name) => Some(query),
            TableSource::Sheet => None,
            TableSource::Query(_) | TableSource::Other => {
                let loss = format!("The table {}", known.name);
                if !losses.iter().any(|one| one.starts_with(&loss)) {
                    losses.push(loss);
                }
                continue;
            }
        };
        let columns = layout.columns().enumerate();
        let columns = columns.map(|(index, (name, column_type))| PlannedColumn {
            id: None,
            name: name.to_owned(),
            column_type,
            rows: Rows::Old(place, index),
        });
        tables.push(PlannedTable {
            id: None,
            name: known.name.clone(),
            query: query.cloned(),
            columns: columns.collect(),
        });
        definitions.tables.push(TableDefinition {
            name: known.name.clone(),
            ..TableDefinition::default()
        });
    }
}

fn has_column(tables: &[PlannedTable], name: &ColumnName) -> bool {
    let of_table = tables.iter().find(|table| table.name == name.table);
    of_table.is_some_and(|table| {
        table
            .columns
            .iter()
            .any(|column| column.name == name.column)
    })
}

/// Puts back what was never read, as Excel wrote it. An object of the document at the same place
/// has replaced it, for example after a column got another name.
fn add_unread(
    unread: Definitions,
    tables: &[PlannedTable],
    definitions: &mut Definitions,
    losses: &mut Vec<String>,
) {
    for table in unread.tables {
        let Some(known) = definitions
            .tables
            .iter_mut()
            .find(|one| one.name == table.name)
        else {
            continue;
        };
        for column in table.calculated_columns {
            let mut now = known.calculated_columns.iter();
            if !now.any(|one| same_name(&one.name, &column.name)) {
                // Its values aren't in the file in a form that can be read.
                losses.push(format!(
                    "The calculated column {}[{}]",
                    column.table, column.name
                ));
            }
        }
        for hierarchy in table.hierarchies {
            let mut now = known.hierarchies.iter();
            if now.any(|one| same_name(&one.name, &hierarchy.name)) {
                continue;
            }
            let has_level = |level: &String| {
                let name = ColumnName {
                    table: table.name.clone(),
                    column: level.clone(),
                };
                has_column(tables, &name)
            };
            if hierarchy.levels.iter().all(has_level) {
                known.hierarchies.push(hierarchy);
            } else {
                losses.push(format!("The hierarchy {}[{}]", table.name, hierarchy.name));
            }
        }
        if let (Some(column), None) = (table.date_column, &known.date_column) {
            let name = ColumnName {
                table: table.name.clone(),
                column,
            };
            if has_column(tables, &name) {
                known.date_column = Some(name.column);
            } else {
                losses.push(format!("The mark of the date table {}", table.name));
            }
        }
    }

    for relationship in unread.relationships {
        let RelationshipDefinition {
            foreign_key,
            primary_key,
            ..
        } = &relationship;
        let is_replaced = definitions.relationships.iter().any(|one| {
            one.foreign_key.table == foreign_key.table && one.primary_key.table == primary_key.table
        });
        if is_replaced {
            continue;
        }
        if has_column(tables, foreign_key) && has_column(tables, primary_key) {
            definitions.relationships.push(relationship);
        } else {
            losses.push(format!(
                "The relationship from {}[{}] to {}[{}]",
                foreign_key.table, foreign_key.column, primary_key.table, primary_key.column
            ));
        }
    }
    for measure in unread.measures {
        let FormulaDefinition { table, name, .. } = &measure;
        if definitions
            .measures
            .iter()
            .any(|one| same_name(&one.name, name))
        {
            continue;
        }
        let mut columns = tables.iter().flat_map(|table| &table.columns);
        let is_free = !columns.any(|column| same_name(&column.name, name));
        if is_free && tables.iter().any(|one| one.name == *table) {
            definitions.measures.push(measure);
        } else {
            losses.push(format!("The measure {name}"));
        }
    }
}

const fn is_number(column_type: StoredColumnType) -> bool {
    match column_type {
        StoredColumnType::WholeNumber
        | StoredColumnType::Decimal
        | StoredColumnType::Currency
        | StoredColumnType::Date => true,
        StoredColumnType::Text | StoredColumnType::Logical => false,
    }
}

/// Excel takes a relationship only between columns of one type, and a primary key only if each row
/// has a value of its own.
fn check_keys(tables: &mut [PlannedTable], definitions: &Definitions) -> Result<(), Refused> {
    let place_of = |tables: &[PlannedTable], name: &ColumnName| {
        let table = tables.iter().position(|table| table.name == name.table)?;
        let mut columns = tables[table].columns.iter();
        Some((
            table,
            columns.position(|column| column.name == name.column)?,
        ))
    };
    for relationship in &definitions.relationships {
        let names = [&relationship.foreign_key, &relationship.primary_key];
        let [foreign, primary] = names.map(|name| place_of(tables, name));
        let (Some(foreign), Some(primary)) = (foreign, primary) else {
            continue;
        };
        let [from, to] = names.map(|name| format!("{}[{}]", name.table, name.column));
        tables[primary.0].columns[primary.1].check_key(&to)?;

        let types =
            [foreign, primary].map(|(table, column)| tables[table].columns[column].column_type);
        if types[0] == types[1] {
            continue;
        }
        let common = [types[1], types[0], StoredColumnType::Decimal]
            .into_iter()
            .find(|wanted| {
                types.into_iter().all(is_number)
                    && [foreign, primary].into_iter().all(|(table, column)| {
                        let column = &tables[table].columns[column];
                        match &column.rows {
                            Rows::Raw(raw) => raw.fits(*wanted),
                            Rows::Packed(_) | Rows::Old(..) => {
                                [column.column_type, StoredColumnType::Decimal].contains(wanted)
                            }
                        }
                    })
            });
        let Some(common) = common else {
            return Err(refused(format!(
                "The relationship from {from} to {to} joins values of different types, so Excel's data model can't hold it."
            )));
        };
        for (table, column) in [foreign, primary] {
            tables[table].columns[column].column_type = common;
        }
    }

    for definition in &definitions.tables {
        let Some(column) = &definition.date_column else {
            continue;
        };
        let name = ColumnName {
            table: definition.name.clone(),
            column: column.clone(),
        };
        if let Some((table, place)) = place_of(tables, &name) {
            let described = format!("{}[{column}]", definition.name);
            let column = &tables[table].columns[place];
            if column.column_type != StoredColumnType::Date {
                return Err(refused(format!(
                    "{described} marks a date table and doesn't hold only dates, so Excel's data model can't hold it."
                )));
            }
            column.check_key(&described)?;
        }
    }
    Ok(())
}

impl PlannedColumn {
    /// Rows of the old model were keys before.
    fn check_key(&self, described: &str) -> Result<(), Refused> {
        match &self.rows {
            Rows::Raw(raw) if !raw.is_key() => Err(refused(format!(
                "{described} is a key and has an empty cell or the same value twice, so Excel's data model can't hold it."
            ))),
            Rows::Raw(_) | Rows::Packed(_) | Rows::Old(..) => Ok(()),
        }
    }

    fn pack(&mut self) -> Result<(), Refused> {
        let Rows::Raw(raw) = &mut self.rows else {
            return Ok(());
        };
        let raw = std::mem::take(raw);
        if raw.has_error {
            return Err(refused(format!(
                "The column {} shows an error in a cell, so Excel's data model can't hold it.",
                self.name
            )));
        }
        if raw.ids.is_empty() {
            return Err(refused(format!(
                "The table of the column {} has no rows, so Excel's data model can't hold it.",
                self.name
            )));
        }
        let packed = raw
            .packed(self.column_type)
            .ok_or_else(|| refused(format!("The column {} has too many values.", self.name)))?;
        self.rows = Rows::Packed(packed);
        Ok(())
    }
}

impl PlannedModel {
    /// The table with this name in the model is loaded by `query`.
    pub fn set_query(&mut self, table: &str, query: TableQuery) {
        let mut tables = self.tables.iter_mut();
        if let Some(table) = tables.find(|one| one.name == table) {
            table.query = Some(query);
        }
    }

    /// Each pivot's summary of a column has to be one of `pivot_measures`.
    ///
    /// # Errors
    ///
    /// The old model's rows can't be read.
    pub fn build(&self, pivot_measures: &[PivotMeasure]) -> Result<BuiltModel, Error> {
        let tables: Vec<NewTable> = self.tables.iter().map(PlannedTable::for_file).collect();
        let model = NewModel {
            id: self.id(),
            definitions: &self.definitions,
            tables: &tables,
            pivot_measures,
        };
        model.build(&|place: ColumnPlace| {
            let column = &self.tables[place.table].columns[place.column];
            match (&column.rows, &self.old) {
                (Rows::Packed(packed), _) => Ok(Cow::Borrowed(packed)),
                (Rows::Old(table, index), Some(old)) => {
                    let mut old = old.borrow_mut();
                    // The columns read before are freed by now.
                    old.forget_used_bytes();
                    let rows = old.column(&self.old_layouts[*table], *index)?;
                    Ok(Cow::Owned(rows.with_number_type(column.column_type)))
                }
                (Rows::Raw(_) | Rows::Old(..), _) => unreachable!("a planned model has its rows"),
            }
        })
    }

    /// The same workbook gives the same file, and another one has another id.
    fn id(&self) -> u128 {
        let half = |seed: u64| {
            let mut hasher = FxHasher::default();
            seed.hash(&mut hasher);
            format!("{:?}", self.definitions).hash(&mut hasher);
            for table in &self.tables {
                table.id.hash(&mut hasher);
                for column in &table.columns {
                    column.id.hash(&mut hasher);
                    if let Rows::Packed(packed) = &column.rows {
                        packed.ids().hash(&mut hasher);
                        for row in 0..u32::try_from(packed.ids().len().min(1_000)).unwrap_or(0) {
                            format!("{:?}", packed.value(row)).hash(&mut hasher);
                        }
                    }
                }
            }
            hasher.finish()
        };
        // The marks of a random GUID.
        const MARKS: u128 = 0xf000_c000_0000_0000_0000;
        const VERSION: u128 = 0x4000_8000_0000_0000_0000;
        let id = u128::from(half(1)) << 64 | u128::from(half(2));
        id & !MARKS | VERSION
    }
}

impl PlannedTable {
    /// How Excel stores its currency type isn't recorded yet, so the new model has decimals.
    fn lost_types(&self) -> impl Iterator<Item = String> + '_ {
        let columns = self.columns.iter();
        let currencies = columns.filter(|column| column.column_type == StoredColumnType::Currency);
        currencies.map(|column| {
            format!(
                "The type Currency of {}[{}], which becomes a decimal number",
                self.name, column.name
            )
        })
    }

    fn for_file(&self) -> NewTable {
        let columns = self.columns.iter();
        NewTable {
            columns: columns
                .map(|column| (column.name.clone(), column.column_type))
                .collect(),
            query: self.query.clone(),
        }
    }
}
