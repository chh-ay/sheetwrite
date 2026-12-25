use sheetwrite_base::{Area, CellPos, Col, Row};

use crate::address::A1Reference;
use crate::edits::workbook::{EditedSheet, EditedWorkbook};
use crate::problem::{Problem, ProblemCode};
use crate::sheet_area::SheetArea;

/// Why the whole list is refused.
pub(super) type Refusal = Box<Problem>;

pub(super) fn sheet_of(
    workbook: &dyn EditedWorkbook,
    address: &A1Reference,
) -> Result<EditedSheet, Refusal> {
    let name = address.sheet_name().ok_or_else(|| {
        Problem::new(ProblemCode::InvalidAddress, "The address names no sheet.")
            .with_hint("Write the sheet's name before the cells, as in Data!A1.")
            .at(address.clone())
    })?;

    sheet_called(workbook, name).map_err(|problem| Box::new(problem.at(address.clone())))
}

pub(super) fn sheet_called(
    workbook: &dyn EditedWorkbook,
    name: &str,
) -> Result<EditedSheet, Refusal> {
    workbook.sheet(name).ok_or_else(|| {
        // No tab has a bracket in its name.
        if name.contains('[') {
            let message = format!("{name} is in a linked workbook, whose cells can't be edited.");
            let problem = Problem::new(ProblemCode::EditNotSupported, message);
            return Box::new(problem.with_hint("Use setLinkedValues for its new values."));
        }
        let message = format!("There is no sheet called {name}.");
        Box::new(Problem::new(ProblemCode::SheetNotFound, message))
    })
}

/// The cells of one edit in one area.
pub(super) struct Target<'s> {
    pub(super) sheet: &'s EditedSheet,
    pub(super) area: Area,
}

impl Target<'_> {
    pub(super) fn reference(&self, area: Area) -> A1Reference {
        A1Reference::new(Some(&self.sheet.name), area)
    }

    pub(super) fn sheet_area(&self, area: Area) -> SheetArea {
        SheetArea {
            sheet_id: self.sheet.sheet_id.clone(),
            area,
        }
    }
}

/// Down each column, as the engine keeps its cells.
pub(super) fn cells_of(area: Area) -> impl Iterator<Item = CellPos> {
    let columns = area.first().col.index()..=area.last().col.index();
    let rows = area.first().row.index()..=area.last().row.index();

    columns.filter_map(Col::new).flat_map(move |column| {
        rows.clone()
            .filter_map(Row::new)
            .map(move |row| CellPos { row, col: column })
    })
}
