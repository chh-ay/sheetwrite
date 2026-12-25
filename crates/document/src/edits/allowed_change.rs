//! What proves that the locks were asked about a change.

use sheetwrite_base::Area;

use crate::cell_block::CellBlock;
use crate::change::Change;
use crate::document::DocumentChanges;
use crate::edits::apply::Permissions;
use crate::edits::closed_cells::refused_cells;
use crate::edits::open_cells::open_cells;
use crate::edits::plan::area_of_sheet;
use crate::edits::problems::RefusedCells;
use crate::edits::target::Target;
use crate::edits::workbook::{area_of_block, EditedSheet, ProtectedWorkbook};
use crate::moved_cells::MadeBy;
use crate::problem::Problem;
use crate::sheet_area::SheetArea;
use crate::sheet_settings::SettingsChange;
use crate::style_runs::StyleRuns;

/// Whoever makes changes takes nothing else, so no edit can forget to ask the locks.
#[derive(Debug)]
pub struct AllowedChange {
    change: Change,
    made_by: MadeBy,
}

impl AllowedChange {
    /// For what the server has confirmed. No lock stops it any more.
    #[must_use]
    pub const fn confirmed(change: Change) -> Self {
        Self {
            change,
            made_by: MadeBy::Peer,
        }
    }

    const fn of_this_person(change: Change) -> Self {
        Self {
            change,
            made_by: MadeBy::ThisPerson,
        }
    }

    #[must_use]
    pub const fn made_by(&self) -> MadeBy {
        self.made_by
    }

    /// Locks protect what is in cells and how it looks. Heights, widths, hidden and
    /// frozen lines change neither, so with one locked cell they can still change.
    ///
    /// # Errors
    ///
    /// The reasons, when the change restyles a line with a locked cell.
    pub(super) fn settings(
        sheet: &EditedSheet,
        change: SettingsChange,
        workbook: &dyn ProtectedWorkbook,
        given: &Permissions,
    ) -> Result<Self, Vec<Problem>> {
        let restyled = change.restyled_lines().into_iter();
        let problems: Vec<Problem> = restyled
            .filter_map(|lines| Some(area_of_sheet(sheet.size)?.with_lines(lines)))
            .flat_map(|area| JudgedCells::ask(&Target { sheet, area }, workbook, given).1)
            .collect();
        if !problems.is_empty() {
            return Err(problems);
        }

        Ok(Self::of_this_person(Change::Document(DocumentChanges {
            settings: vec![(sheet.sheet_id.clone(), change)],
            ..DocumentChanges::default()
        })))
    }

    #[must_use]
    pub const fn change(&self) -> &Change {
        &self.change
    }

    #[must_use]
    pub fn into_change(self) -> Change {
        self.change
    }
}

/// An area whose locks were asked. More of its cells can be closed, and none opened.
pub(super) struct JudgedCells {
    cells: SheetArea,
    closed: Vec<Area>,
}

impl JudgedCells {
    /// With the reasons for the closed cells.
    pub(super) fn ask(
        target: &Target<'_>,
        workbook: &dyn ProtectedWorkbook,
        given: &Permissions,
    ) -> (Self, Vec<Problem>) {
        let mut closed = Vec::new();
        let mut problems = Vec::new();
        for RefusedCells { problem, areas } in refused_cells(target, workbook, given) {
            closed.extend(areas);
            problems.push(problem);
        }

        let cells = target.sheet_area(target.area);
        (Self { cells, closed }, problems)
    }

    pub(super) fn close(&mut self, areas: impl Iterator<Item = Area>) {
        self.closed.extend(areas);
    }

    pub(super) fn open(&self) -> Vec<OpenCells> {
        let areas = open_cells(self.cells.area, &self.closed).into_iter();
        areas
            .map(|area| {
                OpenCells(SheetArea {
                    sheet_id: self.cells.sheet_id.clone(),
                    area,
                })
            })
            .collect()
    }
}

/// Cells that no lock closes. What reaches beyond them gives no change.
pub(super) struct OpenCells(SheetArea);

impl OpenCells {
    pub(super) const fn cells(&self) -> &SheetArea {
        &self.0
    }

    pub(super) const fn area(&self) -> Area {
        self.0.area
    }

    pub(super) fn part(&self, area: Area) -> Option<Self> {
        self.area().covers(area).then(|| {
            Self(SheetArea {
                sheet_id: self.0.sheet_id.clone(),
                area,
            })
        })
    }

    /// The block has the size of the cells.
    pub(super) fn write(self, block: CellBlock) -> Option<AllowedChange> {
        let SheetArea { sheet_id, area } = self.0;
        let first = area.first();

        (area_of_block(first, block.size()) == Some(area)).then(|| {
            AllowedChange::of_this_person(Change::Cells {
                sheet: sheet_id,
                first,
                block: Box::new(block),
            })
        })
    }

    pub(super) fn restyle(&self, styles: StyleRuns) -> Option<AllowedChange> {
        self.area().covers(styles.area()).then(|| {
            AllowedChange::of_this_person(Change::Styles {
                sheet: self.0.sheet_id.clone(),
                styles,
            })
        })
    }

    pub(super) fn clear(self) -> AllowedChange {
        AllowedChange::of_this_person(Change::ClearCells(self.0))
    }
}

#[cfg(test)]
mod tests;
