//! What proves that the locks were asked about a change.

mod moves;
mod undo;

pub(super) use moves::Judged;
pub use undo::AllowedUndo;

use sheetwrite_base::place::Area;

use crate::address::sheet_area::SheetArea;
use crate::cells::cell_block::CellBlock;
use crate::edit::change::BlockCells;
use crate::edit::change::CellChange;
use crate::edit::change::Change;
use crate::edit::edits::closed_cells::refused_content;
use crate::edit::edits::closed_cells::refused_formats;
use crate::edit::edits::closed_cells::Asked;
use crate::edit::edits::open_cells::open_cells;
use crate::edit::edits::problems::RefusedCells;
use crate::edit::edits::target::Target;
use crate::edit::edits::workbook::CalculatedCells;
use crate::edit::edits::workbook::EditedWorkbook;
use crate::edit::edits::workbook::ProtectedWorkbook;
use crate::edit::moved_cells::MadeBy;
use crate::problem::Problem;
use crate::style::style_runs::StyleRuns;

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
    /// For a change of the content, with the reasons for the closed cells.
    pub(super) fn ask(
        target: &Target<'_>,
        workbook: &dyn ProtectedWorkbook,
        asked: &Asked<'_>,
    ) -> WithReasons<Self> {
        let (closed, problems) = areas_and_problems(refused_content(target, workbook, asked));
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

/// Cells that no lock closes, so their content may change. What reaches beyond them gives
/// no change.
pub(super) struct OpenCells(SheetArea);

impl OpenCells {
    pub(super) const fn cells(&self) -> &SheetArea {
        &self.0
    }

    pub(super) const fn area(&self) -> Area {
        self.0.area
    }

    /// The ones in `area`, if any.
    pub(super) fn inside(self, area: Area) -> Option<Self> {
        let SheetArea {
            sheet_id,
            area: own,
        } = self.0;
        own.intersection(area).map(|open| {
            Self(SheetArea {
                sheet_id,
                area: open,
            })
        })
    }
}

/// Cells whose format may change. On a protected sheet that says nothing about their
/// content, so it is no way to write.
pub(super) struct RestylableCells(SheetArea);

impl RestylableCells {
    /// With the reasons for the cells that keep their format.
    pub(super) fn ask(
        target: &Target<'_>,
        workbook: &dyn ProtectedWorkbook,
        asked: &Asked<'_>,
        is_clear: bool,
    ) -> WithReasons<Vec<Self>> {
        let refused = refused_formats(target, workbook, asked, is_clear);
        let (closed, problems) = areas_and_problems(refused);
        let open = open_cells(target.area, &closed).into_iter();
        let cells = open.map(|area| Self(target.sheet_area(area)));
        (cells.collect(), problems)
    }

    pub(super) const fn cells(&self) -> &SheetArea {
        &self.0
    }

    pub(super) fn restyle(&self, styles: StyleRuns) -> Option<AllowedChange> {
        restyled(&self.0, styles)
    }
}

/// Open cells that no pivot fills. A value may stop a spill, as in Excel.
pub(super) struct WritableCells(OpenCells);

impl WritableCells {
    /// `Err` has the pivot.
    pub(super) fn ask(
        cells: Vec<OpenCells>,
        workbook: &dyn EditedWorkbook,
    ) -> Result<Vec<Self>, CalculatedCells> {
        not_calculated(&cells, workbook, false)?;
        Ok(cells.into_iter().map(Self).collect())
    }

    pub(super) const fn open(&self) -> &OpenCells {
        &self.0
    }

    pub(super) fn part(&self, area: Area) -> Option<Self> {
        self.0.area().covers(area).then(|| {
            Self(OpenCells(SheetArea {
                sheet_id: self.0 .0.sheet_id.clone(),
                area,
            }))
        })
    }

    /// The format that a typed text brings, such as that of 5%. As in Excel, a protected
    /// sheet needs no permission for it.
    pub(super) fn restyle_as_typed(&self, styles: StyleRuns) -> Option<AllowedChange> {
        restyled(&self.0 .0, styles)
    }

    /// The block has the size of the cells.
    pub(super) fn write(self, block: CellBlock) -> Option<AllowedChange> {
        let SheetArea { sheet_id, area } = self.0 .0;
        let cells = BlockCells::new(area, block)?;
        let write = CellChange::Block {
            sheet: sheet_id,
            cells,
        };
        Some(AllowedChange::of_this_person(write.into()))
    }
}

/// Open cells that no pivot fills, and no spill whose formula stays.
pub(super) struct ClearableCells(OpenCells);

impl ClearableCells {
    /// Takes all cells of a clear together: a spill can go when its formula is in any of
    /// them. `Err` has the pivot or the spill.
    pub(super) fn ask(
        cells: Vec<OpenCells>,
        workbook: &dyn EditedWorkbook,
    ) -> Result<Vec<Self>, CalculatedCells> {
        not_calculated(&cells, workbook, true)?;
        Ok(cells.into_iter().map(Self).collect())
    }

    pub(super) const fn open(&self) -> &OpenCells {
        &self.0
    }

    pub(super) fn clear(self) -> AllowedChange {
        AllowedChange::of_this_person(Change::Cells(CellChange::ClearCells(self.0 .0)))
    }
}

/// With the problems that say why the other cells stay as they are.
type WithReasons<T> = (T, Vec<Problem>);

fn areas_and_problems(refused: Vec<RefusedCells>) -> WithReasons<Vec<Area>> {
    let mut closed = Vec::new();
    let mut problems = Vec::new();
    for RefusedCells { problem, areas, .. } in refused {
        closed.extend(areas);
        problems.push(problem);
    }

    (closed, problems)
}

/// `None` when the styles reach beyond the cells.
fn restyled(cells: &SheetArea, styles: StyleRuns) -> Option<AllowedChange> {
    cells.area.covers(styles.area()).then(|| {
        AllowedChange::of_this_person(Change::Cells(CellChange::Styles {
            sheet: cells.sheet_id.clone(),
            styles,
        }))
    })
}

fn not_calculated(
    cells: &[OpenCells],
    workbook: &dyn EditedWorkbook,
    is_clear: bool,
) -> Result<(), CalculatedCells> {
    for on_sheet in cells.chunk_by(|one, next| one.0.sheet_id == next.0.sheet_id) {
        let areas: Vec<Area> = on_sheet.iter().map(OpenCells::area).collect();
        let sheet = on_sheet.first().map(|open| &open.0.sheet_id);
        let fixed = sheet.and_then(|sheet_id| workbook.fixed_cells(sheet_id, &areas, is_clear));
        if let Some(calculated) = fixed {
            return Err(calculated);
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests;
