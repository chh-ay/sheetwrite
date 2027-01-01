//! What a change to cells is when somebody else has cut cells, or pushed them aside, before it.

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, CellPos, Col, Row};

use super::left_cells::{CellsLeft, LeftCells};
use super::{CellChange, MoveChange};
use crate::cell_block::builder::BlockError;
use crate::cell_block::BlockContent;
use crate::formula::FormulaReferences;
use crate::ids::SheetId;
use crate::moved_cells::MovedCells;
use crate::sheet_area::SheetArea;

/// The cells stay where they are. Their formulas follow the cells that they read.
struct FollowingFormulas<'a> {
    moved: &'a MovedCells<'a>,
    formulas: &'a dyn FormulaReferences,
}

impl MoveChange {
    /// `None` for a sort: formulas elsewhere go on reading the same places.
    pub(crate) fn as_moved_cells(&self) -> Option<MovedCells<'_>> {
        match self {
            Self::Shift { sheet, shift } => Some(MovedCells::on_sheet(sheet, *shift)),
            Self::CutToSheet {
                source,
                target,
                cut,
            } => Some(MovedCells::cut(source, target, *cut)),
            Self::Permute(_) => None,
        }
    }
}

impl CellChange {
    /// # Errors
    ///
    /// When there is no room for the cells that are left.
    pub(crate) fn after_move(
        &self,
        moved: &MovedCells<'_>,
        formulas: &dyn FormulaReferences,
    ) -> Result<CellsLeft, BlockError> {
        FollowingFormulas { moved, formulas }.left_of(self)
    }
}

impl LeftCells for FollowingFormulas<'_> {
    fn parts(&self, _sheet: &SheetId, area: Area) -> Vec<(Area, Area)> {
        vec![(area, area)]
    }

    fn formula(&self, sheet: &SheetId, text: &str) -> String {
        formula_after(self.moved, text, sheet, self.formulas)
    }
}

/// A formula of a cell on `written_on` as it reads after the move, when its own cell stays.
pub(super) fn formula_after(
    moved: &MovedCells<'_>,
    text: &str,
    written_on: &SheetId,
    formulas: &dyn FormulaReferences,
) -> String {
    formula_taken_along(moved, text, [written_on; 2], formulas)
}

/// The same when its own cell is on the second of these sheets by then.
pub(super) fn formula_taken_along(
    moved: &MovedCells<'_>,
    text: &str,
    [written_on, now_on]: [&SheetId; 2],
    formulas: &dyn FormulaReferences,
) -> String {
    formulas.with_references(text, &mut |reference| {
        let Some(area) = reference.area() else {
            return Some(reference);
        };
        let is_named = reference.sheet_id.is_some();
        let read_on = reference.sheet_id.as_ref().unwrap_or(written_on);
        let followed = moved.follow_reference(&SheetArea {
            sheet_id: read_on.clone(),
            area,
        })?;
        let needs_name = is_named || followed.sheet_id != *now_on;
        let named_sheet = needs_name.then_some(followed.sheet_id);
        Some(reference.moved_to(named_sheet, followed.area))
    })
}

impl CellChange {
    /// The cells whose formulas read some of these.
    pub(crate) fn cells_that_read(
        &self,
        is_read: &dyn Fn(&SheetId, Area) -> bool,
        formulas: &dyn FormulaReferences,
    ) -> Vec<Area> {
        let (block, place): (_, Box<dyn Fn(u32) -> Option<CellPos>>) = match self {
            Self::Block { cells, .. } => {
                let rows = cells.block().size().rows.get();
                let first = cells.area().first();
                let place = move |at| {
                    Some(CellPos {
                        row: Row::new(first.row.index() + at % rows)?,
                        col: Col::new(first.col.index() + at / rows)?,
                    })
                };
                (cells.block(), Box::new(place))
            }
            Self::ScatteredCells { cells, .. } | Self::FollowedFormulas { cells, .. } => {
                let place = |at| cells.places().get(usize_from_u32(at)).copied();
                (cells.block(), Box::new(place))
            }
            Self::ClearCells(_) | Self::Styles { .. } => return Vec::new(),
        };

        let own = block.content().into_iter().flat_map(BlockContent::formulas);
        let reading = own
            .filter(|(_, formula)| reads_any(formula.text(), self.sheet_id(), is_read, formulas));
        let places = reading.filter_map(|(at, _)| place(at));
        places.map(|cell| Area::new(cell, cell)).collect()
    }
}

/// Whether a formula of a cell on `written_on` reads some of the cells.
fn reads_any(
    text: &str,
    written_on: &SheetId,
    is_read: &dyn Fn(&SheetId, Area) -> bool,
    formulas: &dyn FormulaReferences,
) -> bool {
    let mut is_reading = false;
    formulas.with_references(text, &mut |reference| {
        let sheet = reference.sheet_id.as_ref().unwrap_or(written_on);
        if let Some(area) = reference.area() {
            is_reading |= is_read(sheet, area);
        }
        Some(reference)
    });
    is_reading
}
