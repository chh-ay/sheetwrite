//! What must hold for a workbook before its first byte is written: the rules by which this crate's
//! reader refuses a file, and those of Excel.

use rustc_hash::FxHashSet;
use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis};
use sheetwrite_document::SheetName;

use super::NewWorkbook;
use crate::columns::OUTLINE_LEVEL_MAX;
use crate::defined_names::DefinedName;
use crate::error::{Error, Result, SheetFault};
use crate::formats::NewFormats;
use crate::linked_workbooks::LinkedWorkbook;
use crate::rows::RowSettings;
use crate::tables::TakenNames;
use crate::workbook::Visibility;

pub(super) fn check_workbook(workbook: &NewWorkbook) -> Result<()> {
    check_sheets(workbook)?;
    check_names(workbook)?;
    check_tables(workbook)?;
    check_links(&workbook.linked_workbooks)
}

#[cold]
fn refused(fault: SheetFault, subject: String) -> Error {
    Error::from(fault).about(subject)
}

fn check_sheets(workbook: &NewWorkbook) -> Result<()> {
    let mut keys = FxHashSet::default();
    for sheet in &workbook.sheets {
        let is_new =
            SheetName::new(&sheet.name).is_ok_and(|name| keys.insert(name.key().to_owned()));
        if !is_new {
            let subject = format!("the sheet \"{}\"", sheet.name);
            return Err(refused(SheetFault::SheetName, subject));
        }

        if !are_rows_in_order(&sheet.rows) {
            let subject = format!("the row settings of the sheet {}", sheet.name);
            return Err(refused(SheetFault::RowOrder, subject));
        }

        let mut rows = sheet.rows.iter();
        if let Some(run) = rows.find(|run| !are_settings_possible(run, &workbook.formats)) {
            let subject = format!(
                "the row {} of the sheet {}",
                run.rows.first() + 1,
                sheet.name
            );
            return Err(refused(SheetFault::Row, subject));
        }
    }

    let mut sheets = workbook.sheets.iter();
    if !sheets.any(|sheet| sheet.visibility == Visibility::Visible) {
        return Err(SheetFault::NoVisibleSheet.into());
    }

    Ok(())
}

fn are_settings_possible(run: &RowSettings, formats: &NewFormats) -> bool {
    let has_height = run
        .height
        .is_none_or(|height| height.points.is_finite() && height.points >= 0.0);
    let has_style = run
        .style
        .is_none_or(|style| usize_from_u32(style) < formats.count());
    has_height && has_style && run.outline_level <= OUTLINE_LEVEL_MAX
}

fn are_rows_in_order(runs: &[RowSettings]) -> bool {
    runs.iter().all(|run| run.rows.axis() == Axis::Row)
        && runs
            .windows(2)
            .all(|pair| pair[0].rows.last() < pair[1].rows.first())
}

fn check_names(workbook: &NewWorkbook) -> Result<()> {
    let mut keys = FxHashSet::default();
    for defined in &workbook.names {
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

fn check_tables(workbook: &NewWorkbook) -> Result<()> {
    let mut taken_names = TakenNames::of(&workbook.names);
    let mut areas: Vec<Vec<Area>> = vec![Vec::new(); workbook.sheets.len()];
    for table in &workbook.tables {
        let on_sheet = areas.get_mut(table.sheet);
        let is_apart = on_sheet.is_some_and(|others| {
            let is_free = !others.iter().any(|other| other.intersects(table.area()));
            others.push(table.area());
            is_free
        });

        let own = &table.table;
        if !own.fits_with_data() || !is_apart || !taken_names.take(&own.name) {
            let subject = format!("the table \"{}\"", own.name.as_str());
            return Err(refused(SheetFault::Table, subject));
        }

        // Its rows are hidden by a condition that couldn't be read.
        let mut conditions = own
            .filter
            .iter()
            .flat_map(|filter| filter.columns.as_slice());
        if table.is_filtered && conditions.all(|column| column.condition.is_none()) {
            let subject = format!("the filter of the table \"{}\"", own.name.as_str());
            return Err(refused(SheetFault::UnwrittenTable, subject));
        }
    }

    Ok(())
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
