use std::num::NonZeroU32;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Axis, CellPos, Cut, Shift};

use crate::cell_block::CellBlock;
use crate::edits::workbook::{CellStep, NoRoom};
use crate::ids::SheetId;
use crate::object::change::ObjectChanges;
use crate::sheet_area::SheetArea;
use crate::sorted_rows::RowOrder;
use crate::style_runs::StyleRuns;

/// Cells anywhere on a sheet: row `i` of a block with one column goes to place
/// `i`. An undo puts back formulas all over a sheet with it.
#[derive(Clone, Debug)]
pub struct ScatteredCells {
    places: Vec<CellPos>,
    block: Box<CellBlock>,
}

impl ScatteredCells {
    #[must_use]
    pub fn new(places: Vec<CellPos>, block: CellBlock) -> Option<Self> {
        let size = block.size();
        let has_a_place_for_each_row =
            size.columns.get() == 1 && usize_from_u32(size.rows.get()) == places.len();

        has_a_place_for_each_row.then(|| Self {
            places,
            block: Box::new(block),
        })
    }

    #[must_use]
    pub fn places(&self) -> &[CellPos] {
        &self.places
    }

    #[must_use]
    pub const fn block(&self) -> &CellBlock {
        &self.block
    }

    #[must_use]
    pub fn into_parts(self) -> (Vec<CellPos>, CellBlock) {
        (self.places, *self.block)
    }
}

/// One step on the document, applied here and sent to peers.
#[derive(Clone, Debug)]
pub enum Change {
    Shift {
        sheet: SheetId,
        shift: Shift,
    },
    CutToSheet {
        source: SheetId,
        target: SheetId,
        cut: Cut,
    },
    /// A count, not the new size: when two people grow a sheet at once, it gets
    /// the lines of both.
    Grow {
        sheet: SheetId,
        axis: Axis,
        count: NonZeroU32,
    },
    Shrink {
        sheet: SheetId,
        axis: Axis,
        count: NonZeroU32,
    },
    Permute {
        area: SheetArea,
        order: RowOrder,
    },
    Cells {
        sheet: SheetId,
        first: CellPos,
        block: Box<CellBlock>,
    },
    ScatteredCells {
        sheet: SheetId,
        cells: ScatteredCells,
    },
    /// Empties the cells and keeps their styles.
    ClearCells(SheetArea),
    /// Gives each cell its own style and keeps the content.
    Styles {
        sheet: SheetId,
        styles: StyleRuns,
    },
    Objects(ObjectChanges),
}

impl From<CellStep> for Change {
    fn from(step: CellStep) -> Self {
        match step {
            CellStep::Write { area, block } => Self::Cells {
                first: area.area.first(),
                sheet: area.sheet_id,
                block,
            },
            CellStep::Clear(area) => Self::ClearCells(area),
        }
    }
}

/// Why changes can't be made. Then none of them is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeRefusal {
    /// It can work later, when changes are saved or memory is free.
    NoRoom(NoRoom),
    /// It can work later, when the sheet is brought back.
    NoSuchSheet(SheetId),
    /// The sheet is too small now.
    OutsideSheet(SheetArea),
    /// Only the style of a cell would change whose content isn't loaded. It can work
    /// later, when the cell is loaded.
    NotLoaded(SheetArea),
    /// It moves cells or changes objects, which isn't done here. It never works.
    NotOnlyCells,
}

/// The reverse change, then objects and cells: each is written in terms of the
/// ones before it.
#[derive(Clone, Debug, Default)]
pub struct Undo(Vec<Change>);

impl Undo {
    #[must_use]
    pub const fn new(changes: Vec<Change>) -> Self {
        Self(changes)
    }

    #[must_use]
    pub fn changes(&self) -> &[Change] {
        &self.0
    }

    #[must_use]
    pub fn into_changes(self) -> Vec<Change> {
        self.0
    }
}

#[cfg(test)]
mod tests;
