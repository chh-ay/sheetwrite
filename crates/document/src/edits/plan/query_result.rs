//! Writes the new result of a query into its table, as Excel's Refresh does: rows and
//! columns come and go inside the table, and a person's own columns stay. Recorded in Excel
//! 16.0 (build 20625).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{name_key, Area, Axis, CellPos, Lines};

use super::moves::LinesEdit;
use super::{new_block, no_block, not_possible, set, Planner};
use crate::address::A1Reference;
use crate::block_area::{area_of_block, cells_of, offset_in, size_of};
use crate::cell_block::{BlockSize, CellBlock};
use crate::column_id::{ColumnId, ColumnName};
use crate::edits::cell_input::{CellInput, CellInputs};
use crate::edits::edit::{DeleteShift, EditAction, InsertShift};
use crate::edits::locks::allowed_change::EditedObject;
use crate::edits::new_table_plan::given_table_name;
use crate::edits::object_plan::ObjectPlace;
use crate::edits::received_block::ReceivedBlocks;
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
use crate::table::Table;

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
    pub(in crate::edits) fn read(fields: &Fields<'_, '_>, blocks: &mut ReceivedBlocks) -> Self {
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
            rows: fields.read("rows", |input| read_rows(input, blocks)),
        }
    }
}

fn read_rows(input: &mut Input<'_, '_>, blocks: &mut ReceivedBlocks) -> Option<CellBlock> {
    match CellInputs::read(input, blocks, None) {
        CellInputs::Block(block) => {
            let content = block.content();
            if content.is_some_and(|cells| cells.formula_count() > 0) {
                input.explain(|| "has a formula, and a query's result only has values".to_owned());
            }
            Some(block)
        }
        CellInputs::Nothing => None,
        CellInputs::One(_) | CellInputs::Unread(_) => {
            input.explain(|| "needs rows of cells, such as [[1, 2], [3, 4]]".to_owned());
            None
        }
    }
}

/// The columns of the output table for the new result, worked out before a cell moves.
struct ColumnPlan {
    /// Of a person's own columns.
    own_headers: Vec<String>,
    /// Where the table will have each column of the result.
    places: Vec<usize>,
    /// So many new columns come before each of the table's, and behind the last one.
    new_before: Vec<usize>,
    /// Those that go, counted once the new ones are in their places.
    gone: Vec<Range<usize>>,
}

impl ColumnPlan {
    /// `shown` has the table's column for each of the result, which stays where it is, also when
    /// the result has another order: what reads it goes by its id. A new one comes before the next
    /// one of the result that is there already. An own column stays right after the one to its
    /// left, and those at the end stay at the end.
    fn new(table: &Table, output: &QueryOutput, shown: &[Option<ColumnId>]) -> Self {
        let columns = table.columns.as_slice();
        let places: BTreeMap<_, _> = (0..).zip(columns).map(|(at, own)| (&own.id, at)).collect();
        let known = shown.iter().enumerate();
        let in_result: BTreeMap<_, _> = known
            .filter_map(|(index, id)| Some((id.as_ref()?, index)))
            .collect();
        let written: BTreeSet<_> = output_columns(output)
            .iter()
            .map(|column| &column.column_id)
            .collect();
        let is_of_query = |id: &ColumnId| in_result.contains_key(id) || written.contains(id);

        let last_of_query = columns.iter().rposition(|column| is_of_query(&column.id));
        let mut next = last_of_query.map_or(0, |last| last + 1);
        // The new ones of the result before each column of the table, the last one first.
        let mut new_ones = vec![Vec::new(); columns.len() + 1];
        for (index, id) in shown.iter().enumerate().rev() {
            match id {
                Some(there) => {
                    let place = places.get(there);
                    next = *place.expect("`shown_columns` gives only columns of the table");
                }
                None => new_ones[next].push(index),
            }
        }

        let mut own_headers = Vec::new();
        let mut gone: Vec<Range<usize>> = Vec::new();
        let mut places_of_result = vec![0; shown.len()];
        // With and without those that go.
        let (mut place, mut final_place) = (0, 0);
        for (at, new) in new_ones.iter().enumerate() {
            for &index in new.iter().rev() {
                places_of_result[index] = final_place;
                final_place += 1;
            }
            place += new.len();

            let Some(column) = columns.get(at) else {
                break;
            };
            if let Some(&index) = in_result.get(&column.id) {
                places_of_result[index] = final_place;
                final_place += 1;
            } else if is_of_query(&column.id) {
                match gone.last_mut() {
                    Some(run) if run.end == place => run.end += 1,
                    Some(_) | None => gone.push(place..place + 1),
                }
            } else {
                own_headers.push(column.name.as_str().to_owned());
                final_place += 1;
            }
            place += 1;
        }

        Self {
            own_headers,
            places: places_of_result,
            new_before: new_ones.iter().map(Vec::len).collect(),
            gone,
        }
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
            Some((sheet, table)) if output.columns.is_none() => {
                let problem = invalid(
                    "It isn't known which columns of this table came from the query.",
                    "Load the query to a new table: give its output another tableId and startCell.",
                );
                let whole = A1Reference::new(Some(&sheet.name), table.area);
                return Err(Box::new(problem.at(whole)));
            }
            Some((own_sheet, found)) => {
                let (sheet, table) = self.with_data_row(own_sheet, found)?;
                self.fit_table(&sheet, &table, &refreshed)?
            }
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

        let headers: Vec<_> = names.iter().map(ColumnName::as_str).collect();
        let name = given_table_name(output.table_name.as_str())
            .map_err(|problem| Box::new(problem.at(target.reference(area))))?;
        let table = Table::plain(output.table_id.clone(), name, area, &headers)
            .ok_or_else(|| invalid("The result has no columns for a table.", "Name them."))?;
        // Before they are headers, so that an undo finds them as plain cells again.
        self.write_headers(&sheet, &table, area.lines(Axis::Column))?;
        let place = ObjectPlace::on_sheet(sheet);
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
        let shown = shown_columns(table, output, names);
        let plan = ColumnPlan::new(table, output, &shown);
        self.fit_columns(sheet, table, &plan)?;
        if self.list.is_refused {
            return Ok(FittedTable {
                places: plan.places,
                new_rows: None,
            });
        }

        let (own_sheet, now) = self.planned_table(table)?;
        self.name_columns(&own_sheet, &now, &plan.places, &headers_of(&plan, names))?;

        let new_rows = self.fit_rows(&own_sheet, &now, refreshed.row_count())?;
        Ok(FittedTable {
            places: plan.places,
            new_rows,
        })
    }

    /// Gives the columns at these places their names, all at once, so that two can also swap
    /// theirs. One that a person has renamed gets its name back and stays the same column.
    fn name_columns(
        &mut self,
        sheet: &EditedSheet,
        table: &Table,
        places: &[usize],
        headers: &[String],
    ) -> Result<(), Refusal> {
        let named: Vec<_> = places
            .iter()
            .copied()
            .zip(headers.iter().map(String::as_str))
            .collect();
        let after = table.with_headers(&named);
        if table.hides_header {
            let [before, whole] =
                [table.clone(), after].map(|own| DocumentObject::Table(Box::new(own)));
            self.keep_changed(&ObjectPlace::on_sheet(sheet.clone()), before, whole);
            return Ok(());
        }

        // The names follow from the cells, there and back.
        for run in runs(places) {
            let columns = table_columns(sheet, table, &run.places)?;
            self.write_headers(sheet, &after, columns)?;
        }
        Ok(())
    }

    /// Somebody else can have deleted the table's last row, and the result needs a place.
    fn with_data_row(
        &mut self,
        sheet: EditedSheet,
        table: Table,
    ) -> Result<(EditedSheet, Table), Refusal> {
        if table.cells().data_rows().is_some() {
            return Ok((sheet, table));
        }

        let header = table.area.first().row.index();
        let row = Lines::new(Axis::Row, header + 1, 1)
            .ok_or_else(|| not_possible(EditAction::SetQueryResult))?;
        let new = A1Reference::new(Some(&sheet.name), table.area.with_lines(row));
        self.insert_or_delete(&new, LinesEdit::insert(Some(InsertShift::Down)))?;
        if self.list.is_refused {
            return Ok((sheet, table));
        }

        self.planned_table(&table)
    }

    /// The table after all that is planned so far.
    fn planned_table(&mut self, table: &Table) -> Result<(EditedSheet, Table), Refusal> {
        self.make_planned()?;
        self.workbook
            .table_with_id(&table.id)
            .ok_or_else(|| not_possible(EditAction::SetQueryResult))
    }

    /// Takes the new columns in, and then those out that the result doesn't have any more, so
    /// that the table never loses all of them. It keeps its first cell.
    fn fit_columns(
        &mut self,
        sheet: &EditedSheet,
        table: &Table,
        plan: &ColumnPlan,
    ) -> Result<(), Refusal> {
        let to_right = LinesEdit::insert(Some(InsertShift::Right));
        let to_left = LinesEdit::delete(Some(DeleteShift::Left));

        let width = table.columns.as_slice().len();
        let new_count: usize = plan.new_before.iter().sum();
        if new_count > 0 {
            // As in Excel, whole columns of the sheet come in behind the table.
            let behind = columns_at(sheet, table, &(width..width + new_count))?;
            let rows = Lines::new(Axis::Row, 0, Axis::Row.length());
            let whole = behind.areas().first().zip(rows);
            let (cells, rows) = whole.ok_or_else(|| not_possible(EditAction::SetQueryResult))?;
            let room = A1Reference::new(Some(&sheet.name), cells.with_lines(rows));
            self.insert_or_delete(&room, LinesEdit::insert(None))?;

            // In the table's rows, their blank cells go to the places of the new columns.
            let inside = plan.new_before.iter().take(width).sum::<usize>();
            if inside > 0 {
                let blank = columns_at(sheet, table, &(width..width + inside))?;
                self.insert_or_delete(&blank, to_left)?;
            }
            let mut earlier = 0;
            let places = plan.new_before.iter().take(width).enumerate();
            for (place, &new) in places.filter(|(_, new)| **new > 0) {
                let start = place + earlier;
                let room = columns_at(sheet, table, &(start..start + new))?;
                self.insert_or_delete(&room, to_right)?;
                earlier += new;
            }
            if self.list.is_refused {
                return Ok(());
            }
            self.widen(sheet, table, width + new_count)?;
        }

        // From the right, so that each leaves the ones before it in place.
        for run in plan.gone.iter().rev() {
            self.insert_or_delete(&columns_at(sheet, table, run)?, to_left)?;
        }

        Ok(())
    }

    /// Gives the table so many columns from its first cell on. New ones before its first column
    /// moved it to the right, and it doesn't have those behind its last one yet.
    fn widen(
        &mut self,
        sheet: &EditedSheet,
        table: &Table,
        column_count: usize,
    ) -> Result<(), Refusal> {
        let columns = table_columns(sheet, table, &(0..column_count))?;
        let (own_sheet, now) = self.planned_table(table)?;
        let wide = now
            .resized(table.area.with_lines(columns), &[])
            .ok_or_else(|| not_possible(EditAction::SetQueryResult))?;

        // Before they are headers, so that an undo finds them as plain cells again.
        if !now.hides_header {
            let [first, old_first] = [&wide, &now].map(|own| own.area.lines(Axis::Column).first());
            let on_left = usize_from_u32(old_first - first);
            let old_end = on_left + now.columns.as_slice().len();
            let both_sides = [0..on_left, old_end..column_count];
            for new in both_sides.iter().filter(|new| !new.is_empty()) {
                let cells = table_columns(&own_sheet, &wide, new)?;
                self.write_headers(&own_sheet, &wide, cells)?;
            }
        }

        let [before, after] = [now, wide].map(|table| DocumentObject::Table(Box::new(table)));
        self.keep_changed(&ObjectPlace::on_sheet(own_sheet), before, after);
        Ok(())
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
        // Own columns too: a refresh is made whole or not at all.
        let whole = Target {
            sheet,
            area: table.area,
        };
        self.ask_locks(&whole);
        if self.list.is_refused {
            return Ok(());
        }

        for run in runs(&fitted.places) {
            let columns = table_columns(sheet, table, &run.places)?;
            let area = table.area.with_lines(columns).with_lines(data);
            let target = Target { sheet, area };
            match rows {
                Some(all) => {
                    let part = part_in_columns(all, run.first_in_result, run.places.len())?;
                    self.write_block(&target, part, None, None)?;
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
            let source = input.source(&mut block).map_err(no_block)?;
            set(&mut block, area, at, source)?;
        }

        self.write_block(&Target { sheet, area }, block.finish(), None, None)?;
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
            let sheet_id = &target.sheet.sheet_id;
            let written = formula.as_str();
            let own = self
                .workbook
                .formula_at(sheet_id, written, cells.first(), first);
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

/// The table's column that shows each column of the result. A header doesn't count, because a
/// person's own column can have the same one.
fn shown_columns(
    table: &Table,
    output: &QueryOutput,
    names: &[ColumnName],
) -> Vec<Option<ColumnId>> {
    let in_table = table.columns.as_slice().iter();
    let there: BTreeSet<_> = in_table.map(|column| &column.id).collect();
    let written = output_columns(output).iter();
    let by_name: BTreeMap<_, _> = written
        .filter(|column| there.contains(&column.column_id))
        .map(|column| (name_key(column.name.as_str()), &column.column_id))
        .collect();

    let ids = names
        .iter()
        .map(|name| by_name.get(&name_key(name.as_str())));
    ids.map(|id| id.copied().cloned()).collect()
}

/// The names of the result as headers. One that an own column has gets a number, and then it's
/// neither that of another column of the result.
fn headers_of(plan: &ColumnPlan, names: &[ColumnName]) -> Vec<String> {
    let own_headers = plan.own_headers.iter();
    let own: BTreeSet<_> = own_headers.map(|header| name_key(header)).collect();
    let of_result = names.iter().map(|name| name_key(name.as_str()));
    let mut taken: BTreeSet<_> = of_result.chain(own.iter().cloned()).collect();

    let texts = names.iter().map(|name| {
        if !own.contains(&name_key(name.as_str())) {
            return name.as_str().to_owned();
        }
        let mut numbered = (2_u32..).map(|number| format!("{}{number}", name.as_str()));
        numbered
            .find(|other| taken.insert(name_key(other)))
            .expect("a table has fewer columns than there are numbers")
    });
    texts.collect()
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
fn table_columns(
    sheet: &EditedSheet,
    table: &Table,
    places: &Range<usize>,
) -> Result<Lines, Refusal> {
    let first = table.area.first().col.index() + u32_from_usize(places.start);
    Lines::new(Axis::Column, first, u32_from_usize(places.len()))
        .ok_or_else(|| outside_sheet(sheet, table.area.first()))
}

/// The cells of these columns in the table's rows.
fn columns_at(
    sheet: &EditedSheet,
    table: &Table,
    places: &Range<usize>,
) -> Result<A1Reference, Refusal> {
    let columns = table_columns(sheet, table, places)?;
    Ok(A1Reference::new(
        Some(&sheet.name),
        table.area.with_lines(columns),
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
        .selected(size_of(part), &places, &mut |_, text| text.to_owned())
        .map_err(no_block)
}
