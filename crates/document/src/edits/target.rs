use sheetwrite_base::Area;

use crate::address::A1Reference;
use crate::edits::workbook::{EditedSheet, EditedWorkbook, NoCells};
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
    workbook.sheet(name).map_err(|reason| {
        let problem = match reason {
            NoCells::NoSuchSheet => {
                let message = format!("There is no sheet called {name}.");
                Problem::new(ProblemCode::SheetNotFound, message)
            }
            NoCells::EmptySheet => {
                let message = format!("The sheet {name} has no cells to edit.");
                Problem::new(ProblemCode::OutsideSheet, message)
                    .with_hint("Add rows to its data source first.")
            }
        };
        Box::new(problem)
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
