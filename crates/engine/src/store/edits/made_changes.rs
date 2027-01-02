//! Makes changes to cells, and gives back what undoes them.

use sheetwrite_base::{Area, CellPos};
use sheetwrite_document::{
    BlockCells, BlockError, BlockParts, CellBlock, CellChange, Change, ChangeRefusal, NoRoom,
    ObjectChanges, ScatteredCells, SheetArea, SheetId, StyleRuns, Undo,
};

use super::cell_writing::{MarksBefore, Origin, ReservedWrite};
use super::cells_before::parts_of;
use super::held_cells::{cells_of, Place};
use super::room::{NeededRoom, UnsavedLimit};
use crate::cell_area::area_between;
use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

/// The undo is made the same way as the changes, and gives the redo.
#[derive(Debug)]
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "`Workbook::arrive` will read what is sent")
)]
pub(crate) struct MadeChanges {
    /// The last part first.
    pub undo: Undo,
    /// Marks of spills that a new edit needed, made already and in the undo. They are
    /// sent behind its changes.
    pub added: Option<Change>,
    /// Those that changed, as they are now.
    pub changed_objects: ObjectChanges,
    /// The sheets whose settings changed, or moved with rows or columns.
    pub changed_settings: Vec<SheetId>,
    /// A data source that has saved the cells says so with this number.
    pub revision: u64,
}

/// Changes that can be made on the store as it is now.
pub(super) struct CheckedChanges<'c> {
    writes: Vec<CellWrite<'c>>,
    room: NeededRoom<'c>,
}

/// A change whose cells are on a sheet that exists.
pub(super) struct CellWrite<'c> {
    pub(super) sheet_id: &'c SheetId,
    pub(super) sheet: SheetHandle,
    pub(super) cells: WrittenCells<'c>,
}

pub(super) enum WrittenCells<'c> {
    Block(Area, &'c CellBlock),
    Scattered(&'c ScatteredCells),
    Followed(&'c ScatteredCells),
    /// Those of the area that aren't blank become blank.
    Cleared(Area),
    Styles(&'c StyleRuns),
}

impl CellStore {
    /// Whether these changes to cells could be made now. It changes nothing.
    ///
    /// # Errors
    ///
    /// Why they can't be made.
    pub fn check_changes(&self, changes: &[Change]) -> Result<(), ChangeRefusal> {
        let only_cells: Vec<_> = changes
            .iter()
            .map(|change| match change {
                Change::Cells(cells) => Ok(cells),
                Change::Move(_) | Change::Document(_) => {
                    Err(ChangeRefusal::Fault("a check of cells"))
                }
            })
            .collect::<Result<_, _>>()?;
        self.checked(&only_cells, UnsavedLimit::OfThisList, Origin::Own)?;
        Ok(())
    }

    pub(super) fn checked<'c>(
        &self,
        changes: &[&'c CellChange],
        limit: UnsavedLimit,
        origin: Origin,
    ) -> Result<CheckedChanges<'c>, ChangeRefusal> {
        let writes: Vec<_> = changes
            .iter()
            .map(|&change| self.cell_write(change))
            .collect::<Result<_, _>>()?;
        if origin == Origin::Own {
            self.check_kept_content(&writes)?;
        }
        let room = self
            .room_for(&writes, limit)
            .map_err(ChangeRefusal::NoRoom)?;

        Ok(CheckedChanges { writes, room })
    }

    pub(super) fn note_marks(&self, checked: &CheckedChanges<'_>, marks: &mut MarksBefore) {
        self.note_marks_of(&checked.writes, marks);
    }

    /// Gives the sheets of a checked list the size that it needs.
    pub(super) fn grow_for(&mut self, checked: &CheckedChanges<'_>) -> Result<(), ChangeRefusal> {
        self.grow_sheets(&checked.room)
            .map_err(ChangeRefusal::NoRoom)
    }

    /// Each holds what its cells have before the first write, so an undo gives the
    /// same in every order.
    pub(super) fn changes_back(
        &self,
        checked: &CheckedChanges<'_>,
    ) -> Result<Vec<CellChange>, ChangeRefusal> {
        let mut undo = Vec::with_capacity(checked.writes.len());
        for write in &checked.writes {
            undo.extend(self.change_back(write)?);
        }

        Ok(undo)
    }

    /// Writes all of them, or none when there is no memory. It doesn't calculate.
    pub(super) fn write_checked(
        &mut self,
        checked: CheckedChanges<'_>,
        origin: Origin,
        revision: u64,
    ) -> Result<(), ChangeRefusal> {
        // Only cells that wait to be saved take room of their own.
        if origin == Origin::Own && !self.reserve_room(&checked.room, revision) {
            return Err(ChangeRefusal::NoRoom(NoRoom::Memory));
        }
        for write in checked.writes {
            self.write(ReservedWrite::new(write, origin));
        }

        Ok(())
    }

    /// Writes what the cells held before. It needs no check.
    pub(super) fn write_cells_back(&mut self, change: &CellChange) {
        let Ok(write) = self.cell_write(change) else {
            unreachable!("the change was made on this sheet")
        };
        self.write(ReservedWrite::new(write, Origin::Back));
    }

    pub(super) fn stop_noting(&mut self) {
        self.forget_unsaved_cells();
        for sheet in &mut self.sheets {
            sheet.cells.forget_replaced_results();
            sheet.spill.forget_changes();
        }
        if let Some(registry) = self.pivots.as_deref_mut() {
            registry.forget_changes();
        }
    }

    fn cell_write<'c>(&self, change: &'c CellChange) -> Result<CellWrite<'c>, ChangeRefusal> {
        let (sheet_id, cells) = match change {
            CellChange::Block { sheet, cells } => {
                self.check_inside(sheet, cells.area())?;
                (sheet, WrittenCells::Block(cells.area(), cells.block()))
            }
            CellChange::ScatteredCells { sheet, cells } => {
                self.check_scattered(sheet, cells)?;
                (sheet, WrittenCells::Scattered(cells))
            }
            CellChange::FollowedFormulas { sheet, cells } => {
                self.check_scattered(sheet, cells)?;
                (sheet, WrittenCells::Followed(cells))
            }
            CellChange::ClearCells(area) => {
                self.check_inside(&area.sheet_id, area.area)?;
                (&area.sheet_id, WrittenCells::Cleared(area.area))
            }
            CellChange::Styles { sheet, styles } => {
                self.check_inside(sheet, styles.area())?;
                (sheet, WrittenCells::Styles(styles))
            }
        };

        let sheet = self
            .tabs
            .with_id(sheet_id)
            .ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))?;
        Ok(CellWrite {
            sheet_id,
            sheet,
            cells,
        })
    }

    fn check_scattered(
        &self,
        sheet_id: &SheetId,
        cells: &ScatteredCells,
    ) -> Result<(), ChangeRefusal> {
        let mut places = cells.places().iter();
        places.try_for_each(|&at| self.check_inside(sheet_id, Area::new(at, at)))
    }

    pub(super) fn check_inside(&self, sheet_id: &SheetId, area: Area) -> Result<(), ChangeRefusal> {
        let sheet = self
            .tabs
            .with_id(sheet_id)
            .ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))?;

        let (row, column) = place(area.last());
        let cells = &self.sheets[sheet].cells;
        if cells.is_inside(usize_from_u32(row), usize_from_u32(column)) {
            Ok(())
        } else {
            Err(ChangeRefusal::OutsideSheet(SheetArea {
                sheet_id: sheet_id.clone(),
                area,
            }))
        }
    }

    /// A write of styles leaves the content of its cells, so it must be known. An
    /// unsaved cell keeps all of it, and saving would replace the source's.
    fn check_kept_content(&self, writes: &[CellWrite<'_>]) -> Result<(), ChangeRefusal> {
        let not_loaded = writes.iter().find_map(|write| {
            let cells = &self.sheets[write.sheet].cells;
            let is_unknown = |&(row, column): &Place| {
                !cells.is_loaded(usize_from_u32(row), usize_from_u32(column))
            };

            let first = match write.cells {
                WrittenCells::Block(area, block) if block.content().is_none() => {
                    cells_of(area).find(is_unknown)
                }
                WrittenCells::Scattered(all) | WrittenCells::Followed(all)
                    if all.block().content().is_none() =>
                {
                    all.places().iter().copied().map(place).find(is_unknown)
                }
                WrittenCells::Styles(styles) => {
                    styled_cells(styles).map(|(at, _)| at).find(is_unknown)
                }
                WrittenCells::Block(..)
                | WrittenCells::Scattered(_)
                | WrittenCells::Followed(_)
                | WrittenCells::Cleared(_) => None,
            }?;

            Some(SheetArea {
                sheet_id: write.sheet_id.clone(),
                area: area_between(first, first)?,
            })
        });

        not_loaded.map_or(Ok(()), |area| Err(ChangeRefusal::NotLoaded(area)))
    }

    fn room_for<'c>(
        &self,
        writes: &[CellWrite<'c>],
        limit: UnsavedLimit,
    ) -> Result<NeededRoom<'c>, NoRoom> {
        let mut room = NeededRoom::new(limit);

        for write in writes {
            match write.cells {
                WrittenCells::Block(area, block) => {
                    room.reach(write.sheet, [area]);
                    self.add_written(&mut room, write.sheet_id, cells_of(area))?;
                    self.add_formulas(&mut room, block)?;
                }
                WrittenCells::Scattered(cells) | WrittenCells::Followed(cells) => {
                    let single_cells = cells.places().iter().map(|&at| Area::new(at, at));
                    room.reach(write.sheet, single_cells);
                    let places = cells.places().iter().copied().map(place);
                    self.add_written(&mut room, write.sheet_id, places)?;
                    self.add_formulas(&mut room, cells.block())?;
                }
                WrittenCells::Cleared(area) => self.add_cleared(&mut room, write.sheet_id, area)?,
                WrittenCells::Styles(styles) => {
                    room.reach(write.sheet, [styles.area()]);
                    let places = styled_cells(styles).map(|(at, _)| at);
                    self.add_written(&mut room, write.sheet_id, places)?;
                }
            }
        }

        self.check_sizes(&room)?;
        Ok(room)
    }

    /// Whether this would leave everything as it is.
    pub(crate) fn is_already(&self, undo: &Undo) -> bool {
        undo.changes_nothing(|cells| {
            let Ok(write) = self.cell_write(cells) else {
                return false;
            };
            matches!(self.change_back(&write), Ok(Some(now)) if now == *cells)
        })
    }

    /// `None` for a clear of cells that are blank already.
    fn change_back(&self, write: &CellWrite<'_>) -> Result<Option<CellChange>, BlockError> {
        let sheet = write.sheet_id.clone();

        let (places, parts) = match write.cells {
            WrittenCells::Block(area, block) => {
                let before = self.block_before(write.sheet, area, parts_of(block))?;
                let cells = BlockCells::new(area, before).ok_or(BlockError::OutsideBlock)?;
                return Ok(Some(CellChange::Block { sheet, cells }));
            }
            WrittenCells::Scattered(cells) => (cells.places().to_vec(), parts_of(cells.block())),
            WrittenCells::Followed(cells) => {
                let places = cells.places().to_vec();
                let cells = self.scattered_before(write.sheet, places, BlockParts::Content)?;
                return Ok(Some(CellChange::FollowedFormulas { sheet, cells }));
            }
            WrittenCells::Cleared(area) => {
                let filled = self.filled_cells(write.sheet_id, area);
                let places = filled.filter_map(|at| area_between(at, at).map(Area::first));
                (places.collect(), BlockParts::Content)
            }
            WrittenCells::Styles(styles) => {
                let held = self
                    .style_runs(write.sheet, styles.area())
                    .ok_or(BlockError::TooLarge)?;
                let pairs = held.styles().zip(styles.styles());
                let before = StyleRuns::new(styles.area(), pairs.map(|(old, new)| new.and(old)));
                return Ok(Some(CellChange::Styles {
                    sheet,
                    styles: before.ok_or(BlockError::TooLarge)?,
                }));
            }
        };
        if places.is_empty() {
            return Ok(None);
        }

        let cells = self.scattered_before(write.sheet, places, parts)?;
        Ok(Some(CellChange::ScatteredCells { sheet, cells }))
    }
}

pub(super) const fn place(at: CellPos) -> Place {
    (at.row.index(), at.col.index())
}

/// The cells that get a style, with it.
pub(super) fn styled_cells(styles: &StyleRuns) -> impl Iterator<Item = (Place, u32)> + '_ {
    let cells = cells_of(styles.area()).zip(styles.styles());
    cells.filter_map(|(at, style)| Some((at, style?)))
}

#[cfg(test)]
pub(crate) mod tests;
