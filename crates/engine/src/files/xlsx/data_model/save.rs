//! A new data model for an Excel file, made of the document's objects, the rows on the sheets, and
//! what the old model has that nobody here can read.

use std::borrow::Cow;
use std::cell::RefCell;
use std::hash::{Hash, Hasher};

use rustc_hash::FxHasher;
use sheetwrite_document::{
    ChangeError, Document, FileProblems, PackedColumn, PackedValue, Problem, ProblemCode,
    StoredColumnType,
};
pub use sheetwrite_xlsx::{BuiltModel, PivotMeasure, Summary, TableQuery};
use sheetwrite_xlsx::{
    ColumnName, ColumnPlace, Definitions, Error, FormulaDefinition, ModelReader, NewModel,
    PlacedTable, RelationshipDefinition, TableDefinition, TableLayout, TableSource,
};

use self::for_excel::definitions_for_excel;
use self::model_rows::RawColumn;
pub use self::model_rows::{ModelRows, WantedTable};
pub use self::old_model::OldModel;
use self::old_model::OldTable;
use super::from_excel::read_model;
use super::{ModelObjects, ModelTable, TableColumn};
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
    pub losses: FileProblems,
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
#[must_use]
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
    Some(
        document
            .change_from_json(changes)
            .map(|_| plan(tables, &document, rows, old, written_queries)),
    )
}

fn refused(message: String) -> Refused {
    vec![Problem::new(ProblemCode::ModelNotWritten, message)]
}

/// `what` was in the old model and isn't in the new one.
fn lose(losses: &mut FileProblems, what: &str) {
    let message = format!("Excel's data model loses {what}.");
    losses.report((ProblemCode::ModelPartLost, &message), None);
}

/// The ids of a table and a column, by which [`ModelRows`] has the rows.
fn ids(table: &ModelTable, column: &str) -> (String, String) {
    (table.id.as_str().to_owned(), column.to_owned())
}

fn plan(
    workbook_tables: Vec<ModelTable>,
    document: &Document,
    mut rows: ModelRows,
    old: Option<OldModel>,
    written_queries: &[String],
) -> Result<PlannedModel, Refused> {
    let names: Vec<String> = workbook_tables
        .iter()
        .map(|table| table.excel_name.clone())
        .collect();
    let mut losses = FileProblems::default();
    let mut tables = Vec::new();
    let mut models = Vec::new();
    for model in workbook_tables {
        let known = old.as_ref().and_then(|file| file.table(&model.excel_name));
        let planned = plan_table(&model, known, &mut rows, written_queries, &mut losses)?;
        if let Some(table) = planned {
            tables.push(table);
            models.push(model);
        }
    }
    if tables.is_empty() {
        return Err(refused(
            "The data model has no table that Excel can load.".to_owned(),
        ));
    }

    let objects = ModelObjects::of(document);
    let mut definitions = definitions_for_excel(&objects, &models)?;
    add_calculated_columns(&mut tables, &definitions, &objects, &models, &mut rows)?;
    if let Some(file) = &old {
        for (place, table) in file.tables.iter().enumerate() {
            if names.iter().any(|name| same_name(name, &table.name)) {
                continue;
            }
            match plan_old_table(place, table, written_queries) {
                Some(planned) => {
                    definitions.tables.push(TableDefinition {
                        name: planned.name.clone(),
                        ..TableDefinition::default()
                    });
                    tables.push(planned);
                }
                None => lose(&mut losses, &format!("the table {}", table.name)),
            }
        }
        let unread = read_model(&file.definitions, &models, document).unread;
        add_unread_relationships(
            unread.relationships,
            &file.definitions.relationships,
            &tables,
            &mut definitions.relationships,
            &mut losses,
        );
        add_unread(
            unread.tables,
            unread.measures,
            &tables,
            &mut definitions,
            &mut losses,
        );
        for what in &file.left_out {
            lose(&mut losses, what);
        }
    }
    check_keys(&mut tables, &definitions)?;
    for table in &mut tables {
        for column in &mut table.columns {
            column.pack()?;
        }
    }

    let (reader, old_layouts) = match old {
        Some(file) => {
            let layouts = file.tables.into_iter().map(|table| table.layout);
            (Some(RefCell::new(file.reader)), layouts.collect())
        }
        None => (None, Vec::new()),
    };
    Ok(PlannedModel {
        definitions,
        tables,
        losses,
        old: reader,
        old_layouts,
    })
}

/// `known` is the same table in the old model, with its place there. `None` for a table that Excel
/// couldn't load any more.
fn plan_table(
    model: &ModelTable,
    known: Option<(usize, &OldTable)>,
    rows: &mut ModelRows,
    written_queries: &[String],
    losses: &mut FileProblems,
) -> Result<Option<PlannedTable>, Refused> {
    let source = known.map(|(_, table)| &table.source);
    let old_query = match source {
        Some(TableSource::Query(query)) => Some(query),
        Some(TableSource::Sheet | TableSource::Other) | None => None,
    };
    let query = old_query.filter(|query| written_queries.contains(&query.name));
    let mut columns = model.columns.iter();
    let has_rows = columns.any(|column| {
        let key = ids(model, column.id.as_str());
        rows.columns.contains_key(&key)
    });
    // As in Excel, a table whose sheet is deleted keeps the rows that the model has.
    if !has_rows && query.is_none() && source != Some(&TableSource::Sheet) {
        let why = match old_query {
            Some(gone) => format!("whose query {} is no longer in the workbook", gone.name),
            None => "which isn't loaded by a query".to_owned(),
        };
        lose(losses, &format!("the table {}, {why}", model.name));
        return Ok(None);
    }
    if let (Some(gone), None) = (old_query, query) {
        lose(
            losses,
            &format!("the query {} of the table {}", gone.name, model.name),
        );
    }

    let mut planned = model
        .columns
        .iter()
        .map(|column| plan_column(model, column, known, rows))
        .collect::<Result<Vec<_>, _>>()?;
    if let (false, Some((place, table))) = (has_rows, known) {
        // The workbook knows only the columns of a deleted table that something names.
        let mut others = old_columns(place, &table.layout);
        others.retain(|old| !planned.iter().any(|one| same_name(&one.name, &old.name)));
        planned.append(&mut others);
    }
    Ok(Some(PlannedTable {
        id: Some(model.id.as_str().to_owned()),
        name: model.excel_name.clone(),
        query: query.cloned(),
        columns: planned,
    }))
}

/// The rows come from the sheet, or else from the old model.
fn plan_column(
    model: &ModelTable,
    column: &TableColumn,
    known: Option<(usize, &OldTable)>,
    rows: &mut ModelRows,
) -> Result<PlannedColumn, Refused> {
    let in_old = known.and_then(|(place, table)| {
        let mut columns = table.layout.columns().enumerate();
        let (index, (_, column_type)) =
            columns.find(|(_, (name, _))| same_name(name, &column.name))?;
        Some((Rows::Old(place, index), column_type))
    });
    let (source, column_type) = match rows.columns.remove(&ids(model, column.id.as_str())) {
        Some(raw) => {
            let column_type = in_old
                .map(|(_, old_type)| old_type)
                .filter(|old_type| raw.fits(*old_type))
                .unwrap_or_else(|| raw.own_type());
            (Rows::Raw(raw), column_type)
        }
        None => in_old.ok_or_else(|| {
            refused(format!(
                "The rows of {}[{}] aren't there, so Excel gets no data model.",
                model.name, column.name
            ))
        })?,
    };
    Ok(PlannedColumn {
        id: Some(column.id.as_str().to_owned()),
        name: column.name.clone(),
        column_type,
        rows: source,
    })
}

/// A table that nothing in the workbook names any more. It stays if Excel can load it.
fn plan_old_table(
    place: usize,
    table: &OldTable,
    written_queries: &[String],
) -> Option<PlannedTable> {
    let query = match &table.source {
        TableSource::Query(query) if written_queries.contains(&query.name) => Some(query.clone()),
        TableSource::Sheet => None,
        TableSource::Query(_) | TableSource::Other => return None,
    };
    Some(PlannedTable {
        id: None,
        name: table.name.clone(),
        query,
        columns: old_columns(place, &table.layout),
    })
}

fn old_columns(place: usize, layout: &TableLayout) -> Vec<PlannedColumn> {
    let columns = layout.columns().enumerate();
    columns
        .map(|(index, (name, column_type))| PlannedColumn {
            id: None,
            name: name.to_owned(),
            column_type,
            rows: Rows::Old(place, index),
        })
        .collect()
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
            let key = ids(model, object.as_deref().unwrap_or_default());
            let raw = rows.columns.remove(&key).ok_or_else(|| {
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

fn has_column(tables: &[PlannedTable], name: &ColumnName) -> bool {
    let of_table = tables.iter().find(|table| table.name == name.table);
    of_table.is_some_and(|table| {
        table
            .columns
            .iter()
            .any(|column| column.name == name.column)
    })
}

/// Puts back the relationships that were never read, as Excel wrote them. Two tables can have
/// several. If a column got another name, the document has a relationship between the same tables
/// that `old` hasn't: each of those takes the place of one.
fn add_unread_relationships(
    unread: Vec<RelationshipDefinition>,
    old: &[RelationshipDefinition],
    tables: &[PlannedTable],
    relationships: &mut Vec<RelationshipDefinition>,
    losses: &mut FileProblems,
) {
    let mut new: Vec<_> = relationships
        .iter()
        .filter(|one| !old.iter().any(|known| known.joins_columns_of(one)))
        .cloned()
        .collect();
    for relationship in unread {
        let (foreign, primary) = (&relationship.foreign_key, &relationship.primary_key);
        let replaced_by = new.iter().position(|one| {
            one.foreign_key.table == foreign.table && one.primary_key.table == primary.table
        });
        if let Some(place) = replaced_by {
            new.swap_remove(place);
        } else if has_column(tables, foreign) && has_column(tables, primary) {
            relationships.push(relationship);
        } else {
            let what = format!("the relationship from {foreign} to {primary}");
            lose(losses, &what);
        }
    }
}

/// Puts back what else was never read. An object of the document with the same name has replaced it.
fn add_unread(
    unread_tables: Vec<TableDefinition>,
    unread_measures: Vec<FormulaDefinition>,
    tables: &[PlannedTable],
    definitions: &mut Definitions,
    losses: &mut FileProblems,
) {
    for table in unread_tables {
        let mut known_tables = definitions.tables.iter_mut();
        if let Some(known) = known_tables.find(|one| one.name == table.name) {
            add_unread_of_table(table, tables, known, losses);
        }
    }

    for measure in unread_measures {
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
            lose(losses, &format!("the measure {name}"));
        }
    }
}

fn add_unread_of_table(
    unread: TableDefinition,
    tables: &[PlannedTable],
    known: &mut TableDefinition,
    losses: &mut FileProblems,
) {
    let named = |column: String| ColumnName {
        table: unread.name.clone(),
        column,
    };
    for column in unread.calculated_columns {
        let mut now = known.calculated_columns.iter();
        if !now.any(|one| same_name(&one.name, &column.name)) {
            // Its values aren't in the file in a form that can be read.
            let what = format!("the calculated column {}", named(column.name));
            lose(losses, &what);
        }
    }
    for hierarchy in unread.hierarchies {
        let mut now = known.hierarchies.iter();
        if now.any(|one| same_name(&one.name, &hierarchy.name)) {
            continue;
        }
        let mut levels = hierarchy.levels.iter();
        if levels.all(|level| has_column(tables, &named(level.clone()))) {
            known.hierarchies.push(hierarchy);
        } else {
            lose(losses, &format!("the hierarchy {}", named(hierarchy.name)));
        }
    }
    if let (Some(column), None) = (unread.date_column, &known.date_column) {
        let marked = named(column);
        if has_column(tables, &marked) {
            known.date_column = Some(marked.column);
        } else {
            let what = format!("the mark of the date table {}", marked.table);
            lose(losses, &what);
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
        let names = (&relationship.foreign_key, &relationship.primary_key);
        let places = place_of(tables, names.0).zip(place_of(tables, names.1));
        let Some((foreign, primary)) = places else {
            continue;
        };

        let primary_column = &tables[primary.0].columns[primary.1];
        primary_column.check_key(names.1)?;
        let common = tables[foreign.0].columns[foreign.1]
            .common_type(primary_column)
            .ok_or_else(|| {
                let (from, to) = names;
                refused(format!(
                    "The relationship from {from} to {to} joins values of different types, so Excel's data model can't hold it."
                ))
            })?;
        for (table, column) in [foreign, primary] {
            tables[table].columns[column].column_type = common;
        }
    }

    for definition in &definitions.tables {
        let Some(date_column) = &definition.date_column else {
            continue;
        };
        let name = ColumnName {
            table: definition.name.clone(),
            column: date_column.clone(),
        };
        if let Some((table, place)) = place_of(tables, &name) {
            let column = &tables[table].columns[place];
            if column.column_type != StoredColumnType::Date {
                return Err(refused(format!(
                    "{name} marks a date table and doesn't hold only dates, so Excel's data model can't hold it."
                )));
            }
            column.check_key(&name)?;
        }
    }
    Ok(())
}

impl PlannedColumn {
    /// The type that both keys of a relationship can have.
    fn common_type(&self, primary: &Self) -> Option<StoredColumnType> {
        let types = [primary.column_type, self.column_type];
        if types[0] == types[1] {
            return Some(types[0]);
        }

        let are_numbers = types.into_iter().all(is_number);
        let mut choices = types.into_iter().chain([StoredColumnType::Decimal]);
        choices.find(|wanted| are_numbers && self.can_be(*wanted) && primary.can_be(*wanted))
    }

    fn can_be(&self, wanted: StoredColumnType) -> bool {
        match &self.rows {
            Rows::Raw(raw) => raw.fits(wanted),
            Rows::Packed(_) | Rows::Old(..) => {
                [self.column_type, StoredColumnType::Decimal].contains(&wanted)
            }
        }
    }

    /// Rows of the old model were keys before.
    fn check_key(&self, name: &ColumnName) -> Result<(), Refused> {
        match &self.rows {
            Rows::Raw(raw) if !raw.is_key() => Err(refused(format!(
                "{name} is a key and has an empty cell or the same value twice, so Excel's data model can't hold it."
            ))),
            Rows::Raw(_) | Rows::Packed(_) | Rows::Old(..) => Ok(()),
        }
    }

    fn pack(&mut self) -> Result<(), Refused> {
        let Rows::Raw(unpacked) = &mut self.rows else {
            return Ok(());
        };
        let raw = std::mem::take(unpacked);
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

    /// For the id of the model: all rows, and the values of the first ones.
    fn hash_content(&self, hasher: &mut FxHasher) {
        const ROWS_MAX: u32 = 1_000;
        self.id.hash(hasher);
        let Rows::Packed(packed) = &self.rows else {
            return;
        };
        packed.ids().hash(hasher);
        for row in 0..ROWS_MAX {
            match packed.value(row) {
                PackedValue::Blank => {}
                PackedValue::Text(text) => text.hash(hasher),
                PackedValue::Number(number) => number.to_bits().hash(hasher),
                PackedValue::Logical(is_true) => is_true.hash(hasher),
            }
        }
    }
}

impl PlannedModel {
    /// The table with this name in the model is loaded by `query`.
    pub fn set_query(&mut self, table: &str, query: TableQuery) {
        let mut tables = self.tables.iter_mut();
        if let Some(loaded) = tables.find(|one| one.name == table) {
            loaded.query = Some(query);
        }
    }

    /// Each pivot's summary of a column has to be one of `pivot_measures`.
    ///
    /// # Errors
    ///
    /// The old model's rows can't be read.
    pub fn build(&self, pivot_measures: &[PivotMeasure]) -> Result<BuiltModel, Error> {
        let tables = self.definitions.tables.iter().zip(&self.tables);
        let placed = tables.map(|(definition, table)| {
            let columns = table.columns.iter();
            let columns = columns.map(|column| (column.name.as_str(), column.column_type));
            PlacedTable::new(definition, table.query.as_ref(), columns)
        });
        let model = NewModel {
            id: self.id(),
            definitions: &self.definitions,
            tables: placed.collect::<Result<_, Error>>()?,
            pivot_measures,
        };
        model.build(&|place: ColumnPlace| {
            let column = &self.tables[place.table].columns[place.column];
            match (&column.rows, &self.old) {
                (Rows::Packed(packed), _) => Ok(Cow::Borrowed(packed)),
                (Rows::Old(table, index), Some(old)) => {
                    let mut reader = old.borrow_mut();
                    // The columns read before are freed by now.
                    reader.forget_used_bytes();
                    let rows = reader.column(&self.old_layouts[*table], *index)?;
                    Ok(Cow::Owned(rows.with_number_type(column.column_type)))
                }
                (Rows::Raw(_) | Rows::Old(..), _) => unreachable!("a planned model has its rows"),
            }
        })
    }

    /// The same workbook gives the same file. Another one has another id, unless it differs only in
    /// the values of late rows.
    fn id(&self) -> u128 {
        let half = |seed: u64| {
            let mut hasher = FxHasher::default();
            seed.hash(&mut hasher);
            self.definitions.hash(&mut hasher);
            for table in &self.tables {
                table.hash_content(&mut hasher);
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
    fn hash_content(&self, hasher: &mut FxHasher) {
        self.id.hash(hasher);
        for column in &self.columns {
            column.hash_content(hasher);
        }
    }
}
