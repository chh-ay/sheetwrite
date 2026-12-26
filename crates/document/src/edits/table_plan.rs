//! Changing which cells a table has. Its header cells show the names of its columns, so they
//! change along with it.

use std::collections::BTreeSet;

use sheetwrite_base::{sheet_name_key, Area, Axis, CellPos, Lines};

use crate::address::A1Reference;
use crate::edits::object_plan::ObjectPlace;
use crate::edits::plan::{invalid, no_memory, Planner};
use crate::edits::target::{Refusal, Target};
use crate::edits::workbook::EditedSheet;
use crate::object::DocumentObject;
use crate::problem::{Problem, ProblemCode};
use crate::table::Table;

impl Planner<'_> {
    pub(super) fn resize_table(
        &mut self,
        name: &str,
        address: &A1Reference,
    ) -> Result<(), Refusal> {
        let (sheet, before) = self
            .workbook
            .table_named(name)
            .ok_or_else(|| no_such_table(name))?;
        let area = area_for_table(&sheet, &before, address)?;
        if area == before.area {
            self.report_unchanged(address, true);
            return Ok(());
        }

        self.change_table_area(&sheet, before, area)
    }

    /// The first cell of the area is that of the table.
    pub(super) fn change_table_area(
        &mut self,
        sheet: &EditedSheet,
        before: Table,
        area: Area,
    ) -> Result<(), Refusal> {
        let target = Target { sheet, area };
        self.check_size(&target)?;
        let header_texts = if before.hides_header {
            Vec::new()
        } else {
            self.header_texts(&target)?
        };
        let texts: Vec<_> = header_texts.iter().map(String::as_str).collect();
        let resized = before.resized(area, &texts).ok_or_else(|| {
            let (name, place) = (before.name.as_str(), target.reference(area));
            invalid(
                format!("{name} needs at least one of its columns and a row for data in {place}."),
                "Name an area that shares cells with the table.",
                &place,
            )
        })?;

        let old_totals = before.has_totals.then(|| last_row(before.area));
        let new_columns = new_columns(&before, &resized);
        // Before they are headers, so that an undo finds them as plain cells again.
        if !resized.hides_header {
            for column in new_columns {
                self.write_headers(sheet, &resized, column)?;
            }
        }
        self.keep_changed(
            &ObjectPlace::on_sheet(sheet.clone()),
            DocumentObject::Table(Box::new(before)),
            DocumentObject::Table(Box::new(resized)),
        );
        old_totals.map_or(Ok(()), |cells| self.move_totals(&target, cells))
    }

    /// The totals row of a longer table is its new last row, and its cells go there.
    fn move_totals(&mut self, target: &Target<'_>, old_totals: Area) -> Result<(), Refusal> {
        let new_totals = last_row(target.area);
        let columns = target.area.lines(Axis::Column);
        let staying = old_totals.intersection(old_totals.with_lines(columns));
        let Some(moved) = staying.filter(|cells| !new_totals.intersects(*cells)) else {
            return Ok(());
        };

        if self
            .workbook
            .first_content(&target.sheet_area(new_totals))
            .is_some()
        {
            let place = target.reference(new_totals);
            return Err(invalid(
                format!("The totals row would go to {place}, which isn't empty."),
                "End the area in an empty row, or empty this one first.",
                &place,
            ));
        }

        // A cell that is moved inside the table must find it in its new size.
        self.make_planned()?;
        let start = CellPos {
            row: new_totals.first().row,
            col: moved.first().col,
        };
        self.move_cells(
            &target.reference(moved),
            &target.reference(Area::new(start, start)),
            None,
        )
    }

    /// What the first row of the target shows.
    pub(super) fn header_texts(&self, target: &Target<'_>) -> Result<Vec<String>, Refusal> {
        let header = target.sheet_area(first_row(target.area));
        self.check_loaded(target, &header)?;
        self.workbook.header_texts(&header).map_err(no_memory)
    }
}

/// Their header cells may only show the name so far, as a number or a formula does.
fn new_columns(before: &Table, after: &Table) -> Vec<Lines> {
    let known: BTreeSet<_> = before
        .columns
        .as_slice()
        .iter()
        .map(|column| &column.id)
        .collect();
    let columns = after
        .columns
        .as_slice()
        .iter()
        .zip(first_row(after.area).cells());

    columns
        .filter(|(column, _)| !known.contains(&column.id))
        .map(|(_, at)| Area::new(at, at).lines(Axis::Column))
        .collect()
}

pub(super) fn no_such_table(name: &str) -> Refusal {
    let message = format!("There is no table called {name}.");
    Box::new(Problem::new(ProblemCode::ObjectNotFound, message))
}

pub(super) const fn first_row(area: Area) -> Area {
    let (first, last) = (area.first(), area.last());
    Area::new(
        first,
        CellPos {
            row: first.row,
            ..last
        },
    )
}

pub(super) const fn last_row(area: Area) -> Area {
    let (first, last) = (area.first(), area.last());
    Area::new(
        CellPos {
            row: last.row,
            ..first
        },
        last,
    )
}

/// As in Excel, the header row stays where it is.
fn area_for_table(
    sheet: &EditedSheet,
    table: &Table,
    address: &A1Reference,
) -> Result<Area, Refusal> {
    let is_on_its_sheet = address
        .sheet_name()
        .is_none_or(|name| sheet_name_key(name) == sheet_name_key(&sheet.name));
    let &[area] = address.areas() else {
        return Err(invalid(
            format!("{address} is more than one area."),
            "Name one area for the table.",
            address,
        ));
    };
    if !is_on_its_sheet {
        return Err(invalid(
            format!("The table is on {}.", sheet.name),
            "A table is resized on its own sheet. Use moveCells to take it to another one.",
            address,
        ));
    }

    let (rows, new_rows) = (table.area.lines(Axis::Row), area.lines(Axis::Row));
    if !table.hides_header && rows.first() != new_rows.first() {
        return Err(invalid(
            "The header row of a table stays where it is.".to_owned(),
            "Begin the area in the header row.",
            address,
        ));
    }
    // What Excel makes of the rows between isn't recorded.
    if table.has_totals && new_rows.last() < rows.last() {
        return Err(invalid(
            "A table with a totals row can't get shorter this way.".to_owned(),
            "Delete rows of the table instead.",
            address,
        ));
    }

    Ok(area)
}
