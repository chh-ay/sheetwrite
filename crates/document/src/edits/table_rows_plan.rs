//! Showing and hiding the header and the totals row of a table, as Excel does: cells below
//! the table make room for a totals row and come back up without it. Recorded in Excel 16.0
//! (build 20625).

use std::borrow::Cow;

use sheetwrite_base::{Area, Axis, CellPos};

use crate::address::A1Reference;
use crate::cell_block::BlockCell;
use crate::edits::cell_input::CellInput;
use crate::edits::edit::{DeleteShift, EditAction, InsertShift};
use crate::edits::object_plan::ObjectPlace;
use crate::edits::plan::moves::LinesEdit;
use crate::edits::plan::{cell_of, invalid, no_answer, no_block, not_possible, Planner};
use crate::edits::table_plan::{first_row, last_row, no_such_table};
use crate::edits::target::{Refusal, Target};
use crate::edits::workbook::EditedSheet;
use crate::formula::Formula;
use crate::object::DocumentObject;
use crate::short_text::ShortText;
use crate::table::{ColumnTotal, Table, TableColumn, TableFilter, TotalsFunction};

/// What each column shows in the totals row.
type Totals = Vec<Option<ColumnTotal>>;

/// The cell of one column in the totals row.
struct TotalCell<'t> {
    column: &'t TableColumn,
    /// Where the column's own formulas are written for.
    first_data: CellPos,
    at: CellPos,
}

struct NewCell {
    at: CellPos,
    input: CellInput<'static>,
}

impl Planner<'_> {
    pub(super) fn set_table_rows(
        &mut self,
        name: &str,
        header: Option<bool>,
        totals: Option<bool>,
    ) -> Result<(), Refusal> {
        let (sheet, table) = self
            .workbook
            .table_named(name)
            .ok_or_else(|| no_such_table(name))?;
        let changes_header = header.is_some_and(|is_shown| is_shown == table.hides_header);
        let changes_totals = totals.is_some_and(|is_shown| is_shown != table.has_totals);
        if !changes_header && !changes_totals {
            self.report_unchanged(&A1Reference::new(Some(&sheet.name), table.area), true);
            return Ok(());
        }

        if changes_totals {
            if table.has_totals {
                self.hide_totals(&sheet, table)?;
            } else {
                self.show_totals(&sheet, table)?;
            }
        }
        if !changes_header || self.list.is_refused {
            return Ok(());
        }

        self.make_planned()?;
        let (sheet, table) = self
            .workbook
            .table_named(name)
            .ok_or_else(|| no_such_table(name))?;
        if table.hides_header {
            self.show_header(name, &sheet, table)
        } else {
            self.hide_header(&sheet, table)
        }
    }

    fn show_totals(&mut self, sheet: &EditedSheet, table: Table) -> Result<(), Refusal> {
        let area = table.area;
        let shown = table
            .with_totals_row()
            .ok_or_else(|| no_room(sheet, area))?;
        let row = Target {
            sheet,
            area: last_row(shown.area),
        };
        let totals = match table.hidden_totals() {
            Some(hidden) => hidden,
            None => table.first_totals(self.last_column_holds_numbers(&row, &table)?),
        };
        let written = self.new_totals(&row, &table, &totals)?;

        let down = LinesEdit::insert(Some(InsertShift::Down));
        self.insert_or_delete(&row.reference(row.area), down)?;
        if self.list.is_refused {
            return Ok(());
        }

        self.make_planned()?;
        self.change_table(sheet, table, shown);
        for new in written {
            let cell = Target {
                sheet,
                area: Area::new(new.at, new.at),
            };
            self.write_one(&cell, &new.input)?;
        }
        Ok(())
    }

    fn last_column_holds_numbers(&self, row: &Target<'_>, table: &Table) -> Result<bool, Refusal> {
        let Some((_, data)) = table.columns_with_cells().into_iter().flatten().last() else {
            return Ok(false);
        };
        let cells = row.sheet_area(data);
        self.check_loaded(row, &cells)?;
        self.workbook.shows_only_numbers(&cells).map_err(no_block)
    }

    fn new_totals(
        &self,
        row: &Target<'_>,
        table: &Table,
        totals: &Totals,
    ) -> Result<Vec<NewCell>, Refusal> {
        let mut new = Vec::new();
        for (cell, total) in total_cells(table, row.area).zip(totals) {
            let at = cell.at;
            let input = match total {
                None => continue,
                Some(ColumnTotal::Label(label)) => {
                    CellInput::Text(Cow::Owned(label.as_str().to_owned()))
                }
                Some(ColumnTotal::Function(function)) => {
                    let column_name = cell.column.name.as_str();
                    let formula = function.formula(table.name.as_str(), column_name);
                    CellInput::Formula(Cow::Owned(format!("={formula}")))
                }
                Some(ColumnTotal::Formula(formula)) => {
                    let own = self.formula(row, formula.as_str(), cell.first_data, at)?;
                    CellInput::Formula(Cow::Owned(own.into_owned()))
                }
            };
            new.push(NewCell { at, input });
        }

        Ok(new)
    }

    fn hide_totals(&mut self, sheet: &EditedSheet, table: Table) -> Result<(), Refusal> {
        let row = Target {
            sheet,
            area: last_row(table.area),
        };
        let totals = self.shown_totals(&row, &table)?;
        let hidden = table
            .without_totals_row(totals)
            .ok_or_else(|| not_possible(EditAction::SetTableRows))?;

        self.change_table(sheet, table, hidden);
        // Below the table now, so its columns don't lose a row of their own.
        self.make_planned()?;
        let up = LinesEdit::delete(Some(DeleteShift::Up));
        self.insert_or_delete(&row.reference(row.area), up)
    }

    fn shown_totals(&self, row: &Target<'_>, table: &Table) -> Result<Totals, Refusal> {
        let cells = row.sheet_area(row.area);
        self.check_loaded(row, &cells)?;
        let copied = self.workbook.copied_cells(&cells, false);
        let shown = copied.map_err(|reason| no_answer(EditAction::SetTableRows, reason))?;
        let texts = self.header_texts(row)?;

        let totals = total_cells(table, row.area)
            .zip(&texts)
            .map(|(cell, text)| {
                let content = cell_of(&shown.content, row.area, cell.at)
                    .ok_or_else(|| not_possible(EditAction::SetTableRows))?;
                // In Excel it is a text as soon as somebody types it there.
                let is_typed_value = matches!(content, BlockCell::Number(_) | BlockCell::Bool(_));
                let kept = if is_typed_value {
                    BlockCell::Text(text)
                } else {
                    content
                };
                self.total_in(row, table, &cell, &kept)
            });
        totals.collect()
    }

    /// What a cell of the totals row says, as its column keeps it while the row is hidden.
    fn total_in(
        &self,
        row: &Target<'_>,
        table: &Table,
        cell: &TotalCell<'_>,
        content: &BlockCell<'_>,
    ) -> Result<Option<ColumnTotal>, Refusal> {
        let total = match content {
            BlockCell::Blank => return Ok(None),
            BlockCell::Text(text) => ShortText::new(text).map(ColumnTotal::Label),
            BlockCell::Formula(formula) => {
                let text = formula.text();
                let own = text.strip_prefix('=').unwrap_or(text);
                let column_name = cell.column.name.as_str();
                if let Some(function) =
                    TotalsFunction::of_formula(own, table.name.as_str(), column_name)
                {
                    Some(ColumnTotal::Function(function))
                } else {
                    let kept = self.formula(row, text, cell.at, cell.first_data)?;
                    Formula::new(&kept).map(ColumnTotal::Formula)
                }
            }
            BlockCell::Number(_)
            | BlockCell::Bool(_)
            | BlockCell::Error(_)
            | BlockCell::NotLoaded => None,
        };

        total.map(Some).ok_or_else(|| {
            let place = row.reference(Area::new(cell.at, cell.at));
            invalid(
                format!("A hidden totals row can't keep what {place} holds."),
                "Clear the cell first, or write a short text or a formula there.",
                &place,
            )
        })
    }

    fn show_header(
        &mut self,
        name: &str,
        sheet: &EditedSheet,
        table: Table,
    ) -> Result<(), Refusal> {
        let above = table.with_header_row();
        let free = above.filter(|shown| self.is_free(sheet, first_row(shown.area)));
        if let Some(shown) = free {
            return self.add_header(sheet, table, shown);
        }

        let first = first_row(table.area);
        let down = LinesEdit::insert(Some(InsertShift::Down));
        self.insert_or_delete(&A1Reference::new(Some(&sheet.name), first), down)?;
        if self.list.is_refused {
            return Ok(());
        }

        self.make_planned()?;
        let (sheet, moved) = self
            .workbook
            .table_named(name)
            .ok_or_else(|| no_such_table(name))?;
        let shown = moved
            .with_header_row()
            .ok_or_else(|| not_possible(EditAction::SetTableRows))?;
        self.add_header(&sheet, moved, shown)
    }

    fn is_free(&self, sheet: &EditedSheet, area: Area) -> bool {
        let cells = Target { sheet, area }.sheet_area(area);
        self.workbook.first_content(&cells).is_none()
            && self.workbook.tables(&sheet.sheet_id, &[area]).is_empty()
    }

    fn add_header(
        &mut self,
        sheet: &EditedSheet,
        table: Table,
        shown: Table,
    ) -> Result<(), Refusal> {
        // Before they are headers, so that an undo finds them as plain cells again.
        self.write_headers(sheet, &shown, shown.area.lines(Axis::Column))?;
        self.change_table(sheet, table, shown);
        Ok(())
    }

    fn hide_header(&mut self, sheet: &EditedSheet, table: Table) -> Result<(), Refusal> {
        check_filter_shows_all(sheet, &table)?;
        let header = first_row(table.area);
        let hidden = table
            .without_header_row()
            .ok_or_else(|| not_possible(EditAction::SetTableRows))?;

        self.change_table(sheet, table, hidden);
        // No longer cells that name the columns.
        self.make_planned()?;
        self.add_clear(&A1Reference::new(Some(&sheet.name), header))?;
        Ok(())
    }

    fn change_table(&mut self, sheet: &EditedSheet, before: Table, after: Table) {
        self.keep_changed(
            &ObjectPlace::on_sheet(sheet.clone()),
            DocumentObject::Table(Box::new(before)),
            DocumentObject::Table(Box::new(after)),
        );
    }
}

fn total_cells(table: &Table, row: Area) -> impl Iterator<Item = TotalCell<'_>> {
    let columns = table.columns_with_cells().into_iter().flatten();
    columns
        .zip(row.cells())
        .map(|((column, data), at)| TotalCell {
            column,
            first_data: data.first(),
            at,
        })
}

/// Without its header or as plain cells, a table has no buttons that could bring back the
/// rows that its filter hides. Excel shows them again, and no edit can do that yet.
pub(super) fn check_filter_shows_all(sheet: &EditedSheet, table: &Table) -> Result<(), Refusal> {
    if !table.filter.as_ref().is_some_and(TableFilter::hides_rows) {
        return Ok(());
    }

    Err(invalid(
        "The filter of this table hides rows, and its buttons are in the header.".to_owned(),
        "Clear the conditions of the filter first.",
        &A1Reference::new(Some(&sheet.name), first_row(table.area)),
    ))
}

fn no_room(sheet: &EditedSheet, area: Area) -> Refusal {
    let place = A1Reference::new(Some(&sheet.name), area);
    invalid(
        "There is no row for totals below the table.".to_owned(),
        "Move the table up, or delete rows above it.",
        &place,
    )
}
