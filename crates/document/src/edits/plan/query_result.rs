//! Writes the new result of a query into its table, as Excel's Refresh does: rows and
//! columns come and go inside the table, and a person's own columns stay. Recorded in Excel
//! 16.0 (build 20625).

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::ops::Range;

use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{name_key, Area, Axis, CellPos, Lines};

use super::moves::LinesEdit;
use super::{new_block, no_memory, not_possible, set, Planner};
use crate::address::A1Reference;
use crate::block_area::{area_of_block, cells_of, offset_in, size_of};
use crate::cell_block::{BlockSize, CellBlock};
use crate::column_id::{ColumnId, ColumnName};
use crate::edits::allowed_change::EditedObject;
use crate::edits::cell_input::{CellInput, CellInputs};
use crate::edits::edit::{DeleteShift, EditAction, InsertShift};
use crate::edits::object_plan::ObjectPlace;
use crate::edits::target::{Refusal, Target};
use crate::edits::workbook::EditedSheet;
use crate::ids::ObjectId;
use crate::object::patch::ObjectPatch;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::on_demand_object::OnDemandObject;
use crate::problem::{Problem, ProblemCode};
use crate::record::{Fields, Input};
use crate::saved_query::{QueryOutput, QueryOutputColumn, QueryOutputColumns, SavedQuery};
use crate::table::{HeaderText, Table, TableColumn, TableColumns, TableName};

/// More than a workbook has queries.
const DEFINITION_COUNT_MAX: usize = 1_024;

#[derive(Clone, Debug)]
pub struct GivenQueryResult {
    id: ObjectId,
    /// The query and all that it joins, as they were when they ran.
    definitions: Vec<GivenDefinition>,
    column_names: Vec<ColumnName>,
    /// `None` for a result without rows.
    rows: Option<CellBlock>,
}

#[derive(Clone, Debug)]
struct GivenDefinition {
    id: ObjectId,
    fields: Box<str>,
}

impl GivenQueryResult {
    pub(in crate::edits) fn read(fields: &Fields<'_, '_>) -> Self {
        let mut definitions = Vec::new();
        fields.read("definitions", |list| {
            list.each_entry(DEFINITION_COUNT_MAX, |entry| {
                let own = Fields::open(entry, &["id", "object"]);
                definitions.push(GivenDefinition {
                    id: own.field("id"),
                    fields: own.read("object", |object| object.raw_object()),
                });
            });
        });

        Self {
            id: fields.field("id"),
            definitions,
            column_names: fields.read("columnNames", |list| {
                list.list(usize_from_u32(Axis::Column.length()))
            }),
            rows: fields.read("rows", read_rows),
        }
    }
}

fn read_rows(input: &mut Input<'_, '_>) -> Option<CellBlock> {
    match CellInputs::read(input) {
        CellInputs::Block(block) => {
            let content = block.content();
            if content.is_some_and(|cells| cells.formula_count() > 0) {
                input.explain(|| "has a formula, and a query's result only has values".to_owned());
            }
            Some(block)
        }
        CellInputs::Nothing => None,
        CellInputs::One(_) => {
            input.explain(|| "needs rows of cells, such as [[1, 2], [3, 4]]".to_owned());
            None
        }
    }
}

/// A column of the output table.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Slot {
    /// Somebody added it, so it isn't the query's. With its header.
    Own(String),
    /// It showed a column of the last result.
    Shown(ColumnId),
    New,
}

impl Slot {
    fn own_header(&self) -> Option<&str> {
        if let Self::Own(header) = self {
            Some(header)
        } else {
            None
        }
    }
}

/// The columns of a table while it gets those of the new result.
struct Slots(Vec<Slot>);

impl Slots {
    fn position_of(&self, id: &ColumnId) -> Option<usize> {
        let is_it = |slot: &Slot| matches!(slot, Slot::Shown(shown) if shown == id);
        self.0.iter().position(is_it)
    }

    /// Before the next column of the result that is there already. An own column stays right
    /// after the one to its left, and those at the end stay at the end.
    fn place_before(&self, later: &[Option<ColumnId>]) -> usize {
        let next = later.iter().flatten().find_map(|id| self.position_of(id));
        next.unwrap_or_else(|| {
            let last = self.0.iter().rposition(|slot| slot.own_header().is_none());
            last.map_or(0, |position| position + 1)
        })
    }

    /// The positions of the result's columns, in their order.
    fn of_query(&self) -> Vec<usize> {
        let slots = self.0.iter().enumerate();
        slots
            .filter(|(_, slot)| slot.own_header().is_none())
            .map(|(position, _)| position)
            .collect()
    }
}

/// A query whose result comes in.
struct Refreshed<'e> {
    query: &'e SavedQuery,
    output: &'e QueryOutput,
    given: &'e GivenQueryResult,
}

impl Refreshed<'_> {
    fn names(&self) -> &[ColumnName] {
        &self.given.column_names
    }

    /// A table has at least one row.
    fn row_count(&self) -> u32 {
        let rows = self.given.rows.as_ref();
        rows.map_or(1, |cells| cells.size().rows.get())
    }
}

/// Neighbours in the table and in the result.
struct Run {
    first_in_result: usize,
    places: Range<usize>,
}

/// The table as the result needs it.
struct FittedTable {
    /// Where its columns are, one for each of the result.
    places: Vec<usize>,
    new_rows: Option<Lines>,
}

impl Planner<'_> {
    pub(super) fn set_query_result(&mut self, given: &GivenQueryResult) -> Result<(), Refusal> {
        let place = self.place_of_object(None, ObjectType::SavedQuery)?;
        let before = self.object(&place, ObjectType::SavedQuery, given.id.clone())?;
        let query = before
            .saved_query()
            .ok_or_else(|| not_possible(EditAction::SetQueryResult))?;
        self.check_definitions(query, &given.definitions)?;
        let output = query
            .output
            .as_ref()
            .ok_or_else(|| invalid("The query loads to no table.", "Give it an output first."))?;
        check_shape(given)?;

        let refreshed = Refreshed {
            query,
            output,
            given,
        };
        let fitted = match self.workbook.table_with_id(&output.table_id) {
            Some((sheet, table)) => self.fit_table(&sheet, &table, &refreshed)?,
            None => self.add_output_table(&refreshed)?,
        };
        if self.list.is_refused {
            return Ok(());
        }

        self.make_planned()?;
        let made = self.workbook.table_with_id(&output.table_id);
        let (sheet, table) = made.ok_or_else(|| not_possible(EditAction::SetQueryResult))?;
        self.write_result(&sheet, &table, &fitted, given.rows.as_ref())?;
        let after = with_output_columns(&refreshed, &table, &fitted.places);
        let whole = DocumentObject::from(OnDemandObject::SavedQuery(Box::new(after)));
        self.keep_changed(&place, before.clone(), whole);
        Ok(())
    }

    /// Of the query and of all that it joins, because each of them makes the result.
    fn check_definitions(
        &self,
        query: &SavedQuery,
        given: &[GivenDefinition],
    ) -> Result<(), Refusal> {
        let place = self.place_of_object(None, ObjectType::SavedQuery)?;
        let mut needed = vec![query.clone()];
        let mut position = 0;
        while let Some(stored) = needed.get(position).cloned() {
            position += 1;
            let mut all = given.iter();
            let found = all.find(|definition| definition.id == stored.id);
            let ran = found.ok_or_else(|| {
                let message = format!(
                    "definitions doesn't have the query {}.",
                    stored.name.as_str()
                );
                invalid(&message, "Name the query and every query that it joins.")
            })?;
            let read = DocumentObject::read_new(ObjectType::SavedQuery, &ran.id, &ran.fields)
                .map_err(|error| self.unreadable_object(".definitions", &error))?;
            let is_same = read
                .saved_query()
                .is_some_and(|own| own.source == stored.source && own.steps == stored.steps);
            if !is_same {
                let message = format!(
                    "The query {} has changed since it ran.",
                    stored.name.as_str()
                );
                let problem = Problem::new(ProblemCode::WorkbookChanged, message);
                return Err(Box::new(problem.with_hint("Refresh it again.")));
            }

            let is_new = |id: &&ObjectId| needed.iter().all(|other| other.id != **id);
            let joined: Vec<_> = stored.joined_query_ids().filter(is_new).collect();
            for id in joined {
                let query = self.object(&place, ObjectType::SavedQuery, id.clone())?;
                needed.extend(query.saved_query().cloned());
            }
        }

        Ok(())
    }

    fn add_output_table(&mut self, refreshed: &Refreshed<'_>) -> Result<FittedTable, Refusal> {
        let (output, names) = (refreshed.output, refreshed.names());
        let start = &output.start_cell;
        let sheet = self
            .workbook
            .sheet_with_id(&start.sheet_id)
            .ok_or_else(|| {
                let message = "The sheet that the query loads to is gone.";
                Box::new(Problem::new(ProblemCode::SheetNotFound, message))
            })?;
        let column_count = u32_from_usize(names.len());
        let area = BlockSize::new(refreshed.row_count() + 1, column_count)
            .and_then(|size| area_of_block(start.cell, size))
            .ok_or_else(|| outside_sheet(&sheet, start.cell))?;
        let target = Target {
            sheet: &sheet,
            area,
        };
        self.check_size(&target)?;
        self.check_loaded(&target, &target.sheet_area(area))?;
        if !self.workbook.has_nothing(&target.sheet_area(area)) {
            let message = "The query's table needs cells that hold something else.";
            let problem = Problem::new(ProblemCode::InvalidEdit, message)
                .with_hint("Clear them, or load the query to another place.");
            return Err(Box::new(problem.at(target.reference(area))));
        }

        let table = new_table(output, area, names)
            .ok_or_else(|| invalid("The result has no columns for a table.", "Name them."))?;
        let place = ObjectPlace::on_sheet(sheet.clone());
        self.keep_object(
            &place,
            EditedObject::New(DocumentObject::Table(Box::new(table))),
        );
        Ok(FittedTable {
            places: (0..names.len()).collect(),
            new_rows: None,
        })
    }

    fn fit_table(
        &mut self,
        sheet: &EditedSheet,
        table: &Table,
        refreshed: &Refreshed<'_>,
    ) -> Result<FittedTable, Refusal> {
        let (output, names) = (refreshed.output, refreshed.names());
        let shown: Vec<_> = names
            .iter()
            .map(|name| shown_column(table, output, name))
            .collect();
        let slots = self.fit_columns(sheet, table, output, &shown)?;
        let places = slots.of_query();

        self.make_planned()?;
        let shifted = self.workbook.table_with_id(&table.id);
        let (own_sheet, now) = shifted.ok_or_else(|| not_possible(EditAction::SetQueryResult))?;
        let headers = headers_of(&slots, names);
        let after = renewed(&now, &slots, &shown, &headers)
            .ok_or_else(|| outside_sheet(&own_sheet, now.area.first()))?;
        let [before, whole] =
            [now, after.clone()].map(|table| DocumentObject::Table(Box::new(table)));
        let place = ObjectPlace::on_sheet(own_sheet.clone());
        self.keep_changed(&place, before, whole);

        let new_rows = self.fit_rows(&own_sheet, &after, refreshed.row_count())?;
        Ok(FittedTable { places, new_rows })
    }

    /// Makes room for new columns, and takes out those that the result doesn't have any more.
    fn fit_columns(
        &mut self,
        sheet: &EditedSheet,
        table: &Table,
        output: &QueryOutput,
        shown: &[Option<ColumnId>],
    ) -> Result<Slots, Refusal> {
        let is_of_query = |id: &ColumnId| {
            shown.iter().flatten().any(|other| other == id)
                || output_columns(output)
                    .iter()
                    .any(|own| own.column_id == *id)
        };
        let columns = table.columns.as_slice().iter();
        let mut slots = Slots(
            columns
                .map(|column| {
                    if is_of_query(&column.id) {
                        Slot::Shown(column.id.clone())
                    } else {
                        Slot::Own(column.name.as_str().to_owned())
                    }
                })
                .collect(),
        );

        for (index, _) in shown.iter().enumerate().filter(|(_, id)| id.is_none()) {
            let at = slots.place_before(shown.get(index..).unwrap_or_default());
            slots.0.insert(at, Slot::New);
            self.make_room(sheet, table, at, slots.0.len() - 1)?;
        }

        // From the right, so that each leaves the ones before it in place.
        for at in (0..slots.0.len()).rev() {
            let is_gone = matches!(slots.0.get(at), Some(Slot::Shown(id)) if !shown.contains(&Some(id.clone())));
            if is_gone {
                slots.0.remove(at);
                let gone = column_at(sheet, table, at)?;
                self.insert_or_delete(&gone, LinesEdit::delete(Some(DeleteShift::Left)))?;
            }
        }

        Ok(slots)
    }

    /// As in Excel, a whole column of the sheet comes in behind the table. In the table's rows, its
    /// blank cells then go to the place of the new column.
    fn make_room(
        &mut self,
        sheet: &EditedSheet,
        table: &Table,
        at: usize,
        column_count: usize,
    ) -> Result<(), Refusal> {
        let behind = column_at(sheet, table, column_count)?;
        let rows = Lines::new(Axis::Row, 0, Axis::Row.length());
        let whole = behind.areas().first().zip(rows);
        let (cells, rows) = whole.ok_or_else(|| not_possible(EditAction::SetQueryResult))?;
        let room = A1Reference::new(Some(&sheet.name), cells.with_lines(rows));
        self.insert_or_delete(&room, LinesEdit::insert(None))?;
        if at == column_count {
            return Ok(());
        }

        self.insert_or_delete(&behind, LinesEdit::delete(Some(DeleteShift::Left)))?;
        let place = column_at(sheet, table, at)?;
        self.insert_or_delete(&place, LinesEdit::insert(Some(InsertShift::Right)))
    }

    /// As in Excel, the last row stays the last one: rows come and go right before it.
    fn fit_rows(
        &mut self,
        sheet: &EditedSheet,
        table: &Table,
        row_count: u32,
    ) -> Result<Option<Lines>, Refusal> {
        let data = table
            .cells()
            .data_rows()
            .ok_or_else(|| not_possible(EditAction::SetQueryResult))?;
        let rows = |first, count| Lines::new(Axis::Row, first, count);
        let reference = |lines| A1Reference::new(Some(&sheet.name), table.area.with_lines(lines));

        if let Some(new) = row_count
            .checked_sub(data.count())
            .and_then(|count| rows(data.last(), count))
        {
            let down = LinesEdit::insert(Some(InsertShift::Down));
            self.insert_or_delete(&reference(new), down)?;
            return Ok(Some(new));
        }

        let gone_count = data.count().saturating_sub(row_count);
        if let Some(gone) = rows(data.last() - gone_count, gone_count) {
            let up = LinesEdit::delete(Some(DeleteShift::Up));
            self.insert_or_delete(&reference(gone), up)?;
        }
        Ok(None)
    }

    fn write_result(
        &mut self,
        sheet: &EditedSheet,
        table: &Table,
        fitted: &FittedTable,
        rows: Option<&CellBlock>,
    ) -> Result<(), Refusal> {
        let data = table
            .cells()
            .data_rows()
            .ok_or_else(|| not_possible(EditAction::SetQueryResult))?;
        let whole = Target {
            sheet,
            area: table.area,
        };
        let open = self.ask_locks(&whole).open();
        if !matches!(open.as_slice(), [all] if all.area() == table.area) {
            self.list.is_refused = true;
            return Ok(());
        }

        for run in runs(&fitted.places) {
            let columns = table_columns(table, &run.places)?;
            if !table.hides_header {
                self.write_headers(sheet, table, columns)?;
            }

            let area = table.area.with_lines(columns).with_lines(data);
            let target = Target { sheet, area };
            match rows {
                Some(all) => {
                    let part = part_in_columns(all, run.first_in_result, run.places.len())?;
                    self.write_block(&target, part, None)?;
                }
                None => {
                    self.add_clear(&target.reference(area))?;
                }
            }
        }

        fitted.new_rows.map_or(Ok(()), |new| {
            self.fill_own_columns(sheet, table, fitted, new)
        })
    }

    /// Writes the names of the table's columns into their header cells.
    pub(in crate::edits) fn write_headers(
        &mut self,
        sheet: &EditedSheet,
        table: &Table,
        columns: Lines,
    ) -> Result<(), Refusal> {
        let top = Area::new(table.area.first(), table.area.first());
        let area = top.with_lines(columns);
        let mut block = new_block(area)?;
        let left = table.area.first().col.index();
        for at in cells_of(area) {
            let position = usize_from_u32(at.col.index() - left);
            let header = table.columns.as_slice().get(position);
            let text = header.map_or("", |column| column.name.as_str());
            let input = CellInput::Text(Cow::Borrowed(text));
            let source = input.source(&mut block).map_err(no_memory)?;
            set(&mut block, area, at, source)?;
        }

        self.write_block(&Target { sheet, area }, block.finish(), None)?;
        Ok(())
    }

    /// The formula of an own column goes into the new rows, as when a person adds them.
    fn fill_own_columns(
        &mut self,
        sheet: &EditedSheet,
        table: &Table,
        fitted: &FittedTable,
        new_rows: Lines,
    ) -> Result<(), Refusal> {
        let columns = table.columns_with_cells().into_iter().flatten();
        for (position, (column, cells)) in columns.enumerate() {
            let Some(formula) = &column.formula else {
                continue;
            };
            if fitted.places.contains(&position) {
                continue;
            }

            let target = Target {
                sheet,
                area: cells.with_lines(new_rows),
            };
            let first = target.area.first();
            let own = self.formula(&target, formula.as_str(), cells.first(), first)?;
            let text = CellInput::Formula(Cow::Owned(own.into_owned()));
            self.write_one(&target, &text)?;
        }

        Ok(())
    }

    /// Nothing when both are the same.
    pub(in crate::edits) fn keep_changed(
        &mut self,
        place: &ObjectPlace,
        before: DocumentObject,
        after: DocumentObject,
    ) {
        let between = ObjectPatch::between(place.scope(), &before, after.into());
        if let Some(patch) = between.filter(|changed| !changed.is_empty()) {
            self.keep_object(place, EditedObject::Changed { before, patch });
        }
    }
}

/// So that the next refresh finds them again, also under another header.
fn with_output_columns(refreshed: &Refreshed<'_>, table: &Table, places: &[usize]) -> SavedQuery {
    let columns = table.columns.as_slice();
    let pairs = refreshed.names().iter().zip(places);
    let shown = pairs.filter_map(|(name, &position)| {
        Some(QueryOutputColumn {
            name: name.clone(),
            column_id: columns.get(position)?.id.clone(),
        })
    });

    SavedQuery {
        output: Some(QueryOutput {
            columns: QueryOutputColumns::new(shown.collect()),
            ..refreshed.output.clone()
        }),
        ..refreshed.query.clone()
    }
}

fn invalid(message: &str, hint: &str) -> Refusal {
    Box::new(Problem::new(ProblemCode::InvalidEdit, message.to_owned()).with_hint(hint))
}

fn outside_sheet(sheet: &EditedSheet, at: CellPos) -> Refusal {
    let message = "The query's result doesn't fit on the sheet.";
    let place = A1Reference::new(Some(&sheet.name), Area::new(at, at));
    Box::new(Problem::new(ProblemCode::OutsideSheet, message).at(place))
}

fn check_shape(given: &GivenQueryResult) -> Result<(), Refusal> {
    let name_count = given.column_names.len();
    if name_count == 0 {
        return Err(invalid(
            "The result has no columns.",
            "Name them in columnNames.",
        ));
    }

    let mut keys = BTreeSet::new();
    let mut names = given.column_names.iter();
    if let Some(again) = names.find(|name| !keys.insert(name_key(name.as_str()))) {
        let message = format!("columnNames has {} twice.", again.as_str());
        return Err(invalid(&message, "Give each column its own name."));
    }

    let column_count = given.rows.as_ref().map(|rows| rows.size().columns.get());
    match column_count.map(usize_from_u32) {
        Some(count) if count != name_count => Err(invalid(
            &format!("The rows have {count} cells, and there are {name_count} columnNames."),
            "Give each column one name.",
        )),
        Some(_) | None => Ok(()),
    }
}

fn output_columns(output: &QueryOutput) -> &[QueryOutputColumn] {
    output
        .columns
        .as_ref()
        .map_or(&[], QueryOutputColumns::as_slice)
}

/// The table's column that shows this column of the result. A table that no refresh has
/// written yet, such as one from a file, only has its headers to go by.
fn shown_column(table: &Table, output: &QueryOutput, name: &ColumnName) -> Option<ColumnId> {
    let key = name_key(name.as_str());
    let in_table = table.columns.as_slice();
    if output.columns.is_none() {
        let found = in_table
            .iter()
            .find(|column| name_key(column.name.as_str()) == key)?;
        return Some(found.id.clone());
    }

    let mut known = output_columns(output).iter();
    let id = &known
        .find(|column| name_key(column.name.as_str()) == key)?
        .column_id;
    in_table
        .iter()
        .any(|column| column.id == *id)
        .then(|| id.clone())
}

/// The names of the result as headers. None can be that of an own column.
fn headers_of(slots: &Slots, names: &[ColumnName]) -> Vec<String> {
    let is_own = |tried: &str| {
        let key = name_key(tried);
        let mut own = slots.0.iter().filter_map(Slot::own_header);
        own.any(|header| name_key(header) == key)
    };

    let texts = names.iter().map(|name| {
        let numbered = (2_u32..).map(|number| format!("{}{number}", name.as_str()));
        let mut tried = std::iter::once(name.as_str().to_owned()).chain(numbered);
        tried.find(|other| !is_own(other)).unwrap_or_default()
    });
    texts.collect()
}

/// The table with the columns of the result. One that is there already gets its name back when
/// a person has given it another, and stays the same column.
fn renewed(
    table: &Table,
    slots: &Slots,
    shown: &[Option<ColumnId>],
    headers: &[String],
) -> Option<Table> {
    let in_table = table.columns.as_slice().iter();
    let known: Vec<_> = shown
        .iter()
        .zip(headers)
        .filter_map(|(id, header)| {
            let wanted = id.as_ref()?;
            let position = in_table.clone().position(|column| column.id == *wanted)?;
            Some((position, header.as_str()))
        })
        .collect();

    let mut of_result = headers.iter().map(String::as_str);
    let names: Vec<_> = slots
        .0
        .iter()
        .filter_map(|slot| slot.own_header().or_else(|| of_result.next()))
        .collect();
    table.with_headers(&known).with_columns_named(&names)
}

fn runs(places: &[usize]) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for (index, &place) in places.iter().enumerate() {
        match runs.last_mut() {
            Some(run) if run.places.end == place => run.places.end += 1,
            Some(_) | None => runs.push(Run {
                first_in_result: index,
                places: place..place + 1,
            }),
        }
    }

    runs
}

/// So many columns of the table from this one on, also right beside it.
fn table_columns(table: &Table, places: &Range<usize>) -> Result<Lines, Refusal> {
    let first = table.area.first().col.index() + u32_from_usize(places.start);
    Lines::new(Axis::Column, first, u32_from_usize(places.len()))
        .ok_or_else(|| not_possible(EditAction::SetQueryResult))
}

fn column_at(sheet: &EditedSheet, table: &Table, place: usize) -> Result<A1Reference, Refusal> {
    let column = table_columns(table, &(place..place + 1))?;
    Ok(A1Reference::new(
        Some(&sheet.name),
        table.area.with_lines(column),
    ))
}

/// Those columns of the block.
fn part_in_columns(block: &CellBlock, first: usize, count: usize) -> Result<CellBlock, Refusal> {
    let whole = area_of_block(CellPos::A1, block.size());
    let columns = Lines::new(Axis::Column, u32_from_usize(first), u32_from_usize(count));
    let (Some(area), Some(lines)) = (whole, columns) else {
        return Err(not_possible(EditAction::SetQueryResult));
    };

    let part = area.with_lines(lines);
    let places: Vec<_> = cells_of(part).map(|at| offset_in(area, at)).collect();
    block
        .selected(size_of(part), &places, &mut str::to_owned)
        .map_err(no_memory)
}

fn new_table(output: &QueryOutput, area: Area, names: &[ColumnName]) -> Option<Table> {
    let first_column = TableColumn {
        id: ColumnId::numbered(1),
        name: HeaderText::new("1")?,
        formula: None,
        hidden_total: None,
    };
    let start = Table {
        id: output.table_id.clone(),
        name: TableName::new(output.table_name.as_str())?,
        area: area.with_lines(Lines::new(Axis::Column, area.first().col.index(), 1)?),
        hides_header: false,
        has_totals: false,
        columns: TableColumns::new(vec![first_column])?,
        style: None,
        filter: None,
        sort_keys: None,
    };

    let headers: Vec<_> = names.iter().map(ColumnName::as_str).collect();
    start.with_columns_named(&headers)
}
