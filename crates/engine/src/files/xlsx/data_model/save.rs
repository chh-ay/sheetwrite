//! A new data model for an Excel file, made of the document's objects, the rows on the sheets, and
//! what the old model has that nobody here can read.

use std::borrow::Cow;
use std::cell::RefCell;
use std::hash::{Hash, Hasher};

use rustc_hash::FxHasher;
use sheetwrite_document::{
    ChangeError, Document, FileProblems, PackedColumn, PackedValues, Problem, ProblemCode,
    StoredColumnType,
};
pub use sheetwrite_xlsx::{BuiltModel, MeasureChange, PivotMeasure, Summary, TableQuery};
use sheetwrite_xlsx::{
    ColumnName, ColumnPlace, Definitions, Error, ModelReader, NewModel, PlacedTable,
    TableDefinition, TableLayout, TableSource,
};

use self::for_excel::definitions_for_excel;
use self::model_rows::RawColumn;
pub use self::model_rows::{ModelRows, WantedTable};
pub use self::old_model::OldModel;
use self::old_model::OldTable;
use self::only_measures::measures_alone;
use self::put_back::PutBack;
use super::from_excel::read_model;
use super::objects::{calculated_column, ModelObject};
use super::{ModelTable, TableColumn};
use crate::calc::same_name;
use crate::families::{is_loaded, is_resident, Module};

pub(super) mod for_excel;
mod model_rows;
mod old_model;
mod only_measures;
mod put_back;
#[cfg(test)]
mod tests;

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

/// Why a table is lost.
const DAMAGED: &str = "whose rows are damaged";

/// Excel can't hold the model. Each problem says why.
type Refused = Vec<Problem>;

/// What [`OldModel::with`] needs, if only measures were changed since the file was opened. `None`
/// if the model has to be planned anew. Takes what [`plan_model`] takes, and the summaries that
/// pivots need.
#[must_use]
pub fn change_measures(
    old: &OldModel,
    mut tables: Vec<ModelTable>,
    changes: &str,
    rows: &ModelRows,
    written_queries: &[String],
    pivot_measures: &[PivotMeasure],
) -> Option<MeasureChange> {
    if !is_loaded(Module::Objects) || !is_resident(Module::Dax) {
        return None;
    }

    let mut document = Document::default();
    document.change_from_json(changes).ok()?;
    spell_as_before(&mut tables, Some(old));
    let wanted = measures_alone(old, &tables, &document, rows, written_queries)?;
    // A damaged archive is read again for the new model, which then says what is lost.
    old.reader.measure_change(&wanted, pivot_measures).ok()?
}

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

/// Whether a sheet has its rows.
fn has_rows(table: &ModelTable, rows: &ModelRows) -> bool {
    let mut columns = table.columns.iter();
    columns.any(|column| {
        let key = ids(table, column.id.as_str());
        rows.columns.contains_key(&key)
    })
}

/// The rows that come from the old model are read here once, so that a damaged table is lost by name.
fn check_old_rows(file: &mut OldModel, workbook_tables: &[ModelTable], rows: &ModelRows) {
    file.check_rows(|table| {
        let mut models = workbook_tables.iter();
        !models.any(|model| same_name(&model.excel_name, &table.name) && has_rows(model, rows))
    });
}

/// Later, names are compared as they are.
fn spell_as_before(tables: &mut [ModelTable], old: Option<&OldModel>) {
    for table in tables {
        if let Some((_, known)) = old.and_then(|file| file.table(&table.excel_name)) {
            table.excel_name.clone_from(&known.name);
        }
    }
}

fn plan(
    mut workbook_tables: Vec<ModelTable>,
    document: &Document,
    mut rows: ModelRows,
    mut old: Option<OldModel>,
    written_queries: &[String],
) -> Result<PlannedModel, Refused> {
    if let Some(file) = &mut old {
        check_old_rows(file, &workbook_tables, &rows);
    }
    spell_as_before(&mut workbook_tables, old.as_ref());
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

    let objects = ModelObject::all(document);
    let mut definitions = definitions_for_excel(&objects, &models)?;
    add_calculated_columns(&mut tables, &definitions, &objects, &models, &mut rows)?;
    if let Some(file) = &old {
        for (place, table) in file.tables.iter().enumerate() {
            if names.iter().any(|name| same_name(name, &table.name)) {
                continue;
            }
            match plan_old_table(place, table, written_queries) {
                Ok(planned) => {
                    definitions.tables.push(TableDefinition {
                        name: planned.name.clone(),
                        ..TableDefinition::default()
                    });
                    tables.push(planned);
                }
                Err(why) => lose(&mut losses, &format!("the table {}, {why}", table.name)),
            }
        }
        let mut put_back = PutBack::new(&file.definitions, &tables, &mut definitions);
        for object in read_model(&file.definitions, &models, document).unread {
            if !put_back.keeps(object) {
                lose(&mut losses, &format!("the {object}"));
            }
        }
        for what in &file.left_out {
            lose(&mut losses, what);
        }
    }
    if tables.is_empty() {
        return Err(refused(
            "The data model has no table that Excel can load.".to_owned(),
        ));
    }
    check_keys(&mut tables, &mut definitions, old.as_mut(), &mut losses)?;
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
    let old_query = source.and_then(TableSource::query);
    let query = old_query.filter(|query| written_queries.contains(&query.name));
    let has_rows = has_rows(model, rows);
    // As in Excel, a table whose sheet is deleted keeps the rows that the model has.
    let reason = match old_query {
        _ if has_rows => None,
        _ if known.is_some_and(|(_, table)| table.is_damaged) => Some(DAMAGED.to_owned()),
        _ if query.is_some() || source == Some(&TableSource::Sheet) => None,
        Some(gone) => Some(format!(
            "whose query {} is no longer in the workbook",
            gone.name
        )),
        None => Some("which isn't loaded by a query".to_owned()),
    };
    if let Some(why) = reason {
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
        .map(|column| plan_column(model, column, known, rows, has_rows))
        .collect::<Result<Vec<_>, _>>()?;
    if let Some((place, table)) = known {
        let mut others = old_columns(place, &table.layout);
        others.retain(|old| !planned.iter().any(|one| same_name(&one.name, &old.name)));
        if has_rows {
            // The rows on the sheet may have changed, so the old ones don't belong to them.
            let at_opening = &model.names_at_opening;
            others.retain(|old| !at_opening.iter().any(|name| same_name(name, &old.name)));
            for column in others {
                let what = format!(
                    "the column {}[{}], which no sheet has",
                    model.name, column.name
                );
                lose(losses, &what);
            }
        } else {
            planned.append(&mut others);
        }
    }
    Ok(Some(PlannedTable {
        id: Some(model.id.as_str().to_owned()),
        name: model.excel_name.clone(),
        query: query.cloned(),
        columns: planned,
    }))
}

/// The rows come from the sheet, or else from the old model. A table has all of them from one place.
fn plan_column(
    model: &ModelTable,
    column: &TableColumn,
    known: Option<(usize, &OldTable)>,
    rows: &mut ModelRows,
    is_on_sheet: bool,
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
        None => in_old.filter(|_| !is_on_sheet).ok_or_else(|| {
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

/// A table that nothing in the workbook names any more. It stays if Excel can load it, and the error
/// says why it can't.
fn plan_old_table(
    place: usize,
    table: &OldTable,
    written_queries: &[String],
) -> Result<PlannedTable, &'static str> {
    if table.is_damaged {
        return Err(DAMAGED);
    }
    let query = match &table.source {
        TableSource::Query(query) if written_queries.contains(&query.name) => Some(query.clone()),
        TableSource::Sheet => None,
        TableSource::Query(_) => return Err("whose query is no longer in the workbook"),
        TableSource::Other => return Err("which isn't loaded by a query"),
    };
    Ok(PlannedTable {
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
    objects: &[ModelObject<'_>],
    models: &[ModelTable],
    rows: &mut ModelRows,
) -> Result<(), Refused> {
    for ((table, model), definition) in tables.iter_mut().zip(models).zip(&definitions.tables) {
        for column in &definition.calculated_columns {
            let known = objects.iter().copied();
            let object =
                calculated_column(known, &model.id, |one| one.name.as_str() == column.name)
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
/// has a value of its own. So all keys that relationships join, also through others, get one type.
/// A relationship that would cost a key digits is left out, and those of the old model go first, so
/// that it's a new one.
fn check_keys(
    tables: &mut [PlannedTable],
    definitions: &mut Definitions,
    mut old: Option<&mut OldModel>,
    losses: &mut FileProblems,
) -> Result<(), Refused> {
    let mut groups: Vec<(Vec<(usize, usize)>, StoredColumnType)> = Vec::new();
    let mut relationships = std::mem::take(&mut definitions.relationships);
    if let Some(file) = old.as_deref() {
        let known = &file.definitions.relationships;
        relationships.sort_by_key(|one| !known.iter().any(|old_one| old_one.joins_columns_of(one)));
    }
    for relationship in relationships {
        let names = (&relationship.foreign_key, &relationship.primary_key);
        let places = place_of(tables, names.0).zip(place_of(tables, names.1));
        let Some((foreign, primary)) = places else {
            definitions.relationships.push(relationship);
            continue;
        };

        tables[primary.0].columns[primary.1].check_key(names.1)?;
        let is_joined =
            |group: &[(usize, usize)]| group.contains(&primary) || group.contains(&foreign);
        let of_groups = groups.iter().filter(|(group, _)| is_joined(group));
        let others = of_groups.flat_map(|(group, _)| group);
        let mut keys = vec![primary, foreign];
        keys.extend(others.filter(|key| ![primary, foreign].contains(*key)));
        let columns: Vec<_> = keys
            .iter()
            .map(|(table, column)| &tables[*table].columns[*column])
            .collect();
        let common = common_type(&columns).ok_or_else(|| {
            let (from, to) = names;
            refused(format!(
                "The relationship from {from} to {to} joins values of different types, so Excel's data model can't hold it."
            ))
        })?;
        let mut columns_in_old = keys.iter().filter_map(|(table, column)| {
            let key = &tables[*table].columns[*column];
            match key.rows {
                Rows::Old(..) if key.column_type == common => None,
                Rows::Old(old_table, index) => Some((*table, *column, old_table, index)),
                Rows::Raw(_) | Rows::Packed(_) => None,
            }
        });
        let too_long = columns_in_old.find(|(.., old_table, index)| {
            old.as_deref_mut()
                .is_some_and(|model| model.has_long_numbers(*old_table, *index))
        });
        if let Some((table, column, ..)) = too_long {
            let key = ColumnName {
                table: tables[table].name.clone(),
                column: tables[table].columns[column].name.clone(),
            };
            let (from, to) = names;
            lose(losses, &format!("the relationship from {from} to {to}, because the numbers in {key} are too long for decimal numbers. PivotTables and measures that need it will show other values"));
            continue;
        }

        groups.retain(|(group, _)| !is_joined(group));
        groups.push((keys, common));
        definitions.relationships.push(relationship);
    }
    for (keys, common) in groups {
        for (table, column) in keys {
            tables[table].columns[column].column_type = common;
        }
    }
    check_date_columns(tables, definitions)
}

/// The places of the table and the column.
fn place_of(tables: &[PlannedTable], name: &ColumnName) -> Option<(usize, usize)> {
    let table = tables.iter().position(|table| table.name == name.table)?;
    let mut columns = tables[table].columns.iter();
    let column = columns.position(|column| column.name == name.column)?;
    Some((table, column))
}

fn check_date_columns(tables: &[PlannedTable], definitions: &Definitions) -> Result<(), Refused> {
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

/// The type that all these keys can have. The first one's is taken if it can be.
fn common_type(keys: &[&PlannedColumn]) -> Option<StoredColumnType> {
    let types = || keys.iter().map(|key| key.column_type);
    let first = types().next()?;
    if types().all(|one| one == first) {
        return Some(first);
    }

    let are_numbers = types().all(is_number);
    let mut choices = types().chain([StoredColumnType::Decimal]);
    choices.find(|wanted| are_numbers && keys.iter().all(|key| key.can_be(*wanted)))
}

impl PlannedColumn {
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

    fn hash_content(&self, hasher: &mut FxHasher) {
        self.id.hash(hasher);
        let Rows::Packed(packed) = &self.rows else {
            return;
        };
        packed.ids().hash(hasher);
        match packed.values() {
            PackedValues::Texts(texts) => texts.hash(hasher),
            PackedValues::Numbers(numbers) => {
                for number in numbers {
                    number.to_bits().hash(hasher);
                }
            }
            PackedValues::Longs { numbers, units } => (numbers, units).hash(hasher),
            PackedValues::Scaled { base, magnitude } => {
                (base, magnitude.to_bits()).hash(hasher);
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
            let typed = columns.map(|column| (column.name.as_str(), column.column_type));
            PlacedTable::new(definition, table.query.as_ref(), typed)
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
    /// rows that are still in the old model.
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
