//! What is left of a change to cells when somebody else has cut cells, or pushed them aside,
//! before it.

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, CellPos, Col, Cut, PartShift, Row, Shift};

use super::left_cells::{CellsLeft, LeftCells};
use super::{CellChange, MoveChange};
use crate::block_area::cells_of_lines;
use crate::cell_block::builder::BlockError;
use crate::cell_block::BlockContent;
use crate::formula::FormulaReferences;
use crate::ids::SheetId;
use crate::moved_cells::MovedCells;
use crate::sheet_area::SheetArea;
use crate::undo_steps::others_cells::OthersCells;

/// For both, formulas follow the cells that they read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asker {
    /// It takes something back and gives way: what it would write into cells that somebody has
    /// moved is left out later, so its cells stay where they are.
    UndoStep,
    /// It comes after the move and wins: what a person typed goes along with its cell.
    WaitingEdit,
}

/// Which cells of a change are meant, and where they go.
#[derive(Clone, Copy)]
enum Places {
    All,
    Without(Area),
    TakenBy(Cut),
    Pushed(PartShift),
}

struct FollowingCells<'a> {
    moved: &'a MovedCells<'a>,
    formulas: &'a dyn FormulaReferences,
    places: Places,
    /// `None` for the sheet that the cells are on already.
    lands_on: Option<&'a SheetId>,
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
        moved: &MoveChange,
        asker: Asker,
        formulas: &dyn FormulaReferences,
    ) -> Result<CellsLeft, BlockError> {
        let Some(moved_cells) = moved.as_moved_cells() else {
            return Ok(CellsLeft {
                changes: vec![self.clone()],
                is_shortened: false,
            });
        };
        let left = |places, lands_on| {
            let following = FollowingCells {
                moved: &moved_cells,
                formulas,
                places,
                lands_on,
            };
            following.left_of(self)
        };

        let (source, target, cut) = match (asker, moved) {
            (
                Asker::WaitingEdit,
                MoveChange::Shift {
                    sheet,
                    shift: Shift::Cut(cut),
                },
            ) => (sheet, sheet, *cut),
            (
                Asker::WaitingEdit,
                MoveChange::CutToSheet {
                    source,
                    target,
                    cut,
                },
            ) => (source, target, *cut),
            (
                Asker::WaitingEdit,
                MoveChange::Shift {
                    sheet,
                    shift: Shift::Part(part),
                },
            ) if sheet == self.sheet_id() => return left(Places::Pushed(*part), None),
            _ => return left(Places::All, None),
        };
        if source != self.sheet_id() {
            return left(Places::All, None);
        }

        // What was typed into the target is newer than what the cut puts there.
        let mut taken = left(Places::TakenBy(cut), Some(target))?.changes;
        for change in &mut taken {
            change.set_sheet(target);
        }
        taken.extend(left(Places::Without(cut.source()), None)?.changes);
        Ok(CellsLeft {
            changes: taken,
            is_shortened: false,
        })
    }

    fn set_sheet(&mut self, new: &SheetId) {
        let own = match self {
            Self::Block { sheet, .. }
            | Self::ScatteredCells { sheet, .. }
            | Self::FollowedFormulas { sheet, .. }
            | Self::Styles { sheet, .. } => sheet,
            Self::ClearCells(cells) => &mut cells.sheet_id,
        };
        own.clone_from(new);
    }
}

impl LeftCells for FollowingCells<'_> {
    fn parts(&self, _sheet: &SheetId, area: Area) -> Vec<(Area, Area)> {
        let in_place = |areas: Vec<Area>| areas.into_iter().map(|own| (own, own)).collect();
        match self.places {
            Places::All => vec![(area, area)],
            Places::Without(source) => in_place(area.without(source)),
            Places::TakenBy(cut) => {
                let taken = area.intersection(cut.source()).into_iter();
                taken
                    .filter_map(|own| Some((own, cut.moved_part(own)?)))
                    .collect()
            }
            Places::Pushed(part) => {
                let Some(lane) = cells_of_lines(part.across()) else {
                    return vec![(area, area)];
                };
                let mut parts: Vec<_> = in_place(area.without(lane));
                let beside = area.intersection(lane).into_iter();
                parts.extend(beside.flat_map(|own| part.shift().split(own)));
                parts
            }
        }
    }

    fn formula(&self, sheet: &SheetId, text: &str) -> String {
        let lands_on = self.lands_on.unwrap_or(sheet);
        formula_after(self.moved, text, sheet, lands_on, self.formulas)
    }
}

/// A formula of a cell on `written_on` as it reads after the move, when its own cell is on
/// `lands_on` then.
pub(super) fn formula_after(
    moved: &MovedCells<'_>,
    text: &str,
    written_on: &SheetId,
    lands_on: &SheetId,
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
        let needs_name = is_named || followed.sheet_id != *lands_on;
        let named_sheet = needs_name.then_some(followed.sheet_id);
        Some(reference.moved_to(named_sheet, followed.area))
    })
}

impl CellChange {
    /// The cells whose formulas read some of these.
    pub(crate) fn cells_that_read(
        &self,
        read: &OthersCells,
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
        let reading =
            own.filter(|(_, formula)| reads_any(formula.text(), self.sheet_id(), read, formulas));
        let places = reading.filter_map(|(at, _)| place(at));
        places.map(|cell| Area::new(cell, cell)).collect()
    }
}

/// Whether a formula of a cell on `written_on` reads some of the cells.
pub(crate) fn reads_any(
    text: &str,
    written_on: &SheetId,
    cells: &OthersCells,
    formulas: &dyn FormulaReferences,
) -> bool {
    let mut is_reading = false;
    formulas.with_references(text, &mut |reference| {
        let sheet = reference.sheet_id.as_ref().unwrap_or(written_on);
        if let Some(area) = reference.area() {
            is_reading |= cells.on_sheet(sheet).any(|own| own.intersects(area));
        }
        Some(reference)
    });
    is_reading
}
