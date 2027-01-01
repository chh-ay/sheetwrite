//! What proves that the locks were asked about a change.

mod moves;
mod undo;

pub(in crate::edits) use moves::{CutLines, Judged};
pub use undo::AllowedUndo;

use sheetwrite_base::Area;

use crate::cell_block::CellBlock;
use crate::change::{BlockCells, CellChange, Change};
use crate::edits::locks::closed_cells::{refused_content, refused_formats, Asked, FormatWish};
use crate::edits::open_cells::open_cells;
use crate::edits::problems::RefusedCells;
use crate::edits::target::Target;
use crate::edits::workbook::{CalculatedCells, EditedWorkbook, ProtectedWorkbook};
use crate::moved_cells::MadeBy;
use crate::problem::Problem;
use crate::sheet_area::SheetArea;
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
        Self::confirmed_as(change, MadeBy::Peer)
    }

    /// As [`Self::confirmed`], for somebody's undo or redo, which is made as one here too.
    pub(crate) const fn confirmed_as(change: Change, made_by: MadeBy) -> Self {
        Self { change, made_by }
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
pub(in crate::edits) struct JudgedCells {
    cells: SheetArea,
    closed: Vec<Area>,
}

impl JudgedCells {
    /// For a change of the content, with the reasons for the closed cells.
    pub(in crate::edits) fn ask(
        target: &Target<'_>,
        workbook: &dyn ProtectedWorkbook,
        asked: &Asked<'_>,
    ) -> WithReasons<Self> {
        let (closed, problems) = areas_and_problems(refused_content(
            target.sheet,
            &[target.area],
            workbook,
            asked,
        ));
        let cells = target.sheet_area(target.area);
        (Self { cells, closed }, problems)
    }

    pub(in crate::edits) fn close(&mut self, areas: impl Iterator<Item = Area>) {
        self.closed.extend(areas);
    }

    pub(in crate::edits) fn open(&self) -> Vec<OpenCells> {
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
pub(in crate::edits) struct OpenCells(SheetArea);

impl OpenCells {
    pub(in crate::edits) const fn cells(&self) -> &SheetArea {
        &self.0
    }

    pub(in crate::edits) const fn area(&self) -> Area {
        self.0.area
    }

    /// The ones in `area`, if any.
    pub(in crate::edits) fn inside(self, area: Area) -> Option<Self> {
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
pub(in crate::edits) struct RestylableCells(SheetArea);

impl RestylableCells {
    /// With the reasons for the cells that keep their format.
    pub(in crate::edits) fn ask(
        target: &Target<'_>,
        workbook: &dyn ProtectedWorkbook,
        asked: &Asked<'_>,
        wish: FormatWish<'_>,
    ) -> WithReasons<Vec<Self>> {
        let refused = refused_formats(target.sheet, &[target.area], workbook, asked, wish);
        let (closed, problems) = areas_and_problems(refused);
        let open = open_cells(target.area, &closed).into_iter();
        let cells = open.map(|area| Self(target.sheet_area(area)));
        (cells.collect(), problems)
    }

    pub(in crate::edits) const fn cells(&self) -> &SheetArea {
        &self.0
    }

    pub(in crate::edits) fn restyle(&self, styles: StyleRuns) -> Option<AllowedChange> {
        restyled(&self.0, styles)
    }
}

/// Open cells that no pivot fills. A value may stop a spill, as in Excel.
pub(in crate::edits) struct WritableCells(OpenCells);

impl WritableCells {
    /// `Err` has the pivot.
    pub(in crate::edits) fn ask(
        cells: Vec<OpenCells>,
        workbook: &dyn EditedWorkbook,
    ) -> Result<Vec<Self>, CalculatedCells> {
        not_calculated(&cells, workbook, false)?;
        Ok(cells.into_iter().map(Self).collect())
    }

    pub(in crate::edits) const fn open(&self) -> &OpenCells {
        &self.0
    }

    pub(in crate::edits) fn part(&self, area: Area) -> Option<Self> {
        self.0.area().covers(area).then(|| {
            Self(OpenCells(SheetArea {
                sheet_id: self.0 .0.sheet_id.clone(),
                area,
            }))
        })
    }

    /// The format that a typed text brings, such as that of 5%. As in Excel, a protected
    /// sheet needs no permission for it.
    pub(in crate::edits) fn restyle_as_typed(&self, styles: StyleRuns) -> Option<AllowedChange> {
        restyled(&self.0 .0, styles)
    }

    /// The block has the size of the cells.
    pub(in crate::edits) fn write(self, block: CellBlock) -> Option<AllowedChange> {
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
pub(in crate::edits) struct ClearableCells(OpenCells);

impl ClearableCells {
    /// Takes all cells of a clear together: a spill can go when its formula is in any of
    /// them. `Err` has the pivot or the spill.
    pub(in crate::edits) fn ask(
        cells: Vec<OpenCells>,
        workbook: &dyn EditedWorkbook,
    ) -> Result<Vec<Self>, CalculatedCells> {
        not_calculated(&cells, workbook, true)?;
        Ok(cells.into_iter().map(Self).collect())
    }

    pub(in crate::edits) const fn open(&self) -> &OpenCells {
        &self.0
    }

    pub(in crate::edits) fn clear(self) -> AllowedChange {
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
