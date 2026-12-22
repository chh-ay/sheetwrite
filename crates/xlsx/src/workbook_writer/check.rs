//! What must hold for a workbook before its first byte is written: the rules by which this crate's
//! reader refuses a file, and those of Excel.

use rustc_hash::FxHashSet;
use sheetwrite_base::{Area, Row};
use sheetwrite_document::{SheetName, Style};

use super::NewWorkbook;
use crate::defined_names::DefinedName;
use crate::error::{Error, Result, SheetFault};
use crate::linked_workbooks::LinkedWorkbook;
use crate::tables::{Table, TakenNames};
use crate::workbook::Visibility;

/// Excel opens no workbook with more.
const FORMATS_MAX: usize = 65_490;

pub(super) fn check_workbook(workbook: &NewWorkbook<'_>) -> Result<()> {
    check_sheets(workbook)?;
    check_names(workbook)?;
    check_tables(workbook)?;
    check_links(workbook.linked_workbooks)?;
    check_formats(workbook.cell_formats)
}

#[cold]
fn refused(fault: SheetFault, subject: String) -> Error {
    Error::from(fault).about(subject)
}

fn check_sheets(workbook: &NewWorkbook<'_>) -> Result<()> {
    let mut keys = FxHashSet::default();
    for sheet in workbook.sheets {
        let is_new =
            SheetName::new(sheet.name).is_ok_and(|name| keys.insert(name.key().to_owned()));
        if !is_new {
            let subject = format!("the sheet \"{}\"", sheet.name);
            return Err(refused(SheetFault::SheetName, subject));
        }

        if !are_rows_in_order(sheet.hidden_rows) {
            let subject = format!("the hidden rows of the sheet {}", sheet.name);
            return Err(refused(SheetFault::RowOrder, subject));
        }
    }

    let mut sheets = workbook.sheets.iter();
    if !sheets.any(|sheet| sheet.visibility == Visibility::Visible) {
        return Err(SheetFault::NoVisibleSheet.into());
    }

    Ok(())
}

fn are_rows_in_order(runs: &[[u32; 2]]) -> bool {
    let are_forward = runs.iter().all(|[first, last]| first <= last);
    let are_apart = runs.windows(2).all(|pair| pair[0][1] < pair[1][0]);
    let last_row = runs.last().map_or(0, |run| run[1]);

    are_forward && are_apart && Row::new(last_row).is_some()
}

fn check_names(workbook: &NewWorkbook<'_>) -> Result<()> {
    let mut keys = FxHashSet::default();
    for defined in workbook.names {
        let is_complete = !defined.name.is_empty()
            && defined.has_formula()
            && defined.has_sheet(workbook.sheets.len());
        if !is_complete || !keys.insert(DefinedName::key(defined)) {
            let subject = format!("the name \"{}\"", defined.name);
            return Err(refused(SheetFault::Name, subject));
        }
    }

    Ok(())
}

fn check_tables(workbook: &NewWorkbook<'_>) -> Result<()> {
    let mut taken_names = TakenNames::of(workbook.names);
    let mut areas: Vec<Vec<Area>> = vec![Vec::new(); workbook.sheets.len()];
    for table in workbook.tables {
        let on_sheet = areas.get_mut(table.sheet);
        let is_apart = on_sheet.is_some_and(|others| {
            let is_free = !others.iter().any(|other| other.intersects(table.area));
            others.push(table.area);
            is_free
        });

        let is_complete = table.has_fitting_columns() && has_data_row(table);
        if !is_complete || !is_apart || !taken_names.take(table) {
            let subject = format!("the table \"{}\"", table.name);
            return Err(refused(SheetFault::Table, subject));
        }
    }

    Ok(())
}

/// Excel opens no workbook with a table that is only a header or a totals row.
fn has_data_row(table: &Table) -> bool {
    let special_count = u32::from(table.has_header_row) + u32::from(table.has_totals_row);
    let area = table.area;
    area.last().row.index() - area.first().row.index() >= special_count
}

/// A formula refers to a linked workbook by its place, so none can be left out.
fn check_links(linked_workbooks: &[Option<LinkedWorkbook>]) -> Result<()> {
    for (index, linked) in linked_workbooks.iter().enumerate() {
        let is_complete = linked.as_ref().is_some_and(|book| {
            let mut names = book.names.iter();
            names.all(|name| name.sheet.is_none_or(|place| place < book.sheets.len()))
        });
        if !is_complete {
            let subject = format!("the link [{}]", index + 1);
            return Err(refused(SheetFault::Link, subject));
        }
    }

    Ok(())
}

fn check_formats(formats: &[Style]) -> Result<()> {
    if formats.len() > FORMATS_MAX {
        let subject = format!("{} formats", formats.len());
        return Err(refused(SheetFault::TooManyStyles, subject));
    }

    Ok(())
}
