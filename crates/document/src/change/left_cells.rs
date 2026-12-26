//! What is left of a change to cells when some of its cells can't be written any more.

use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_base::{Area, Axis};

use super::{BlockCells, CellChange, ScatteredCells};
use crate::area_index::AreaIndex;
use crate::block_area::{cells_of, offset_in, size_of};
use crate::cell_block::builder::BlockError;
use crate::cell_block::{BlockSize, CellOffset};
use crate::ids::SheetId;
use crate::sheet_area::SheetArea;
use crate::style_runs::StyleRuns;

#[derive(Debug)]
pub(crate) struct CellsLeft {
    /// Empty when none of the cells is left.
    pub changes: Vec<CellChange>,
    pub is_shortened: bool,
}

/// The change goes on without these cells of its sheet, and nothing has moved.
struct Without(AreaIndex);

impl CellChange {
    /// What is left without the cells in `areas`.
    ///
    /// # Errors
    ///
    /// When there is no room for the cells that are left.
    pub(crate) fn without(&self, areas: &[Area]) -> Result<CellsLeft, BlockError> {
        Without(areas.iter().copied().collect()).left_of(self)
    }
}

impl LeftCells for Without {
    fn parts(&self, _sheet: &SheetId, area: Area) -> Vec<(Area, Area)> {
        let gone: Vec<Area> = self.0.meeting(area).collect();
        let parts = area.without_all(&gone).into_iter();
        parts.map(|part| (part, part)).collect()
    }

    fn formula(&self, _sheet: &SheetId, text: &str) -> String {
        text.to_owned()
    }
}

/// Says which cells are left. The rest follows from that.
pub(super) trait LeftCells {
    /// The parts that are left of an area, each where it was and where it is now.
    fn parts(&self, sheet: &SheetId, area: Area) -> Vec<(Area, Area)>;

    /// What a formula on the sheet says now.
    fn formula(&self, sheet: &SheetId, text: &str) -> String;

    fn left_of(&self, change: &CellChange) -> Result<CellsLeft, BlockError> {
        match change {
            CellChange::Block { sheet, cells } => self.block(sheet, cells),
            CellChange::ScatteredCells { sheet, cells } => {
                let (left, is_shortened) = self.scattered_cells(sheet, cells)?;
                let changes = left.into_iter().map(|cells| CellChange::ScatteredCells {
                    sheet: sheet.clone(),
                    cells,
                });
                Ok(CellsLeft {
                    changes: changes.collect(),
                    is_shortened,
                })
            }
            CellChange::FollowedFormulas { sheet, cells } => {
                let (left, is_shortened) = self.scattered_cells(sheet, cells)?;
                let changes = left.into_iter().map(|cells| CellChange::FollowedFormulas {
                    sheet: sheet.clone(),
                    cells,
                });
                Ok(CellsLeft {
                    changes: changes.collect(),
                    is_shortened,
                })
            }
            CellChange::ClearCells(area) => Ok(self.cleared_cells(area)),
            CellChange::Styles { sheet, styles } => self.styles(sheet, styles),
        }
    }

    fn block(&self, sheet: &SheetId, cells: &BlockCells) -> Result<CellsLeft, BlockError> {
        let whole = cells.area();
        let parts = self.parts(sheet, whole);

        let mut changes = Vec::with_capacity(parts.len());
        for &(before, after) in &parts {
            let places: Vec<_> = offsets_in(whole, before).collect();
            let part = cells
                .block()
                .selected(size_of(before), &places, &mut |text| {
                    self.formula(sheet, text)
                })?;
            changes.push(CellChange::Block {
                sheet: sheet.clone(),
                cells: BlockCells::new(after, part).ok_or(BlockError::TooLarge)?,
            });
        }

        Ok(CellsLeft {
            is_shortened: is_shortened(whole, &parts),
            changes,
        })
    }

    /// Returns whether some of them are gone, too.
    fn scattered_cells(
        &self,
        sheet: &SheetId,
        cells: &ScatteredCells,
    ) -> Result<(Option<ScatteredCells>, bool), BlockError> {
        let count = cells.places().len();
        let mut rows = Vec::with_capacity(count);
        let mut places = Vec::with_capacity(count);
        for (row, &place) in (0..).zip(cells.places()) {
            if let [(_, after)] = self.parts(sheet, Area::new(place, place)).as_slice() {
                rows.push(CellOffset { row, column: 0 });
                places.push(after.first());
            }
        }
        let is_shortened = places.len() < count;
        if places.is_empty() {
            return Ok((None, is_shortened));
        }

        let size = BlockSize::new(u32_from_usize(places.len()), 1).ok_or(BlockError::TooLarge)?;
        let block = cells
            .block()
            .selected(size, &rows, &mut |text| self.formula(sheet, text))?;
        let left = ScatteredCells::new(places, block).ok_or(BlockError::TooLarge)?;
        Ok((Some(left), is_shortened))
    }

    fn cleared_cells(&self, area: &SheetArea) -> CellsLeft {
        let parts = self.parts(&area.sheet_id, area.area);
        let is_shortened = is_shortened(area.area, &parts);
        let changes = parts.into_iter().map(|(_, after)| {
            CellChange::ClearCells(SheetArea {
                sheet_id: area.sheet_id.clone(),
                area: after,
            })
        });

        CellsLeft {
            changes: changes.collect(),
            is_shortened,
        }
    }

    fn styles(&self, sheet: &SheetId, styles: &StyleRuns) -> Result<CellsLeft, BlockError> {
        let whole = styles.area();
        let parts = self.parts(sheet, whole);
        let left = styles.of_parts(&parts).ok_or(BlockError::TooLarge)?;
        let changes = left.into_iter().map(|styles| CellChange::Styles {
            sheet: sheet.clone(),
            styles,
        });

        Ok(CellsLeft {
            changes: changes.collect(),
            is_shortened: is_shortened(whole, &parts),
        })
    }
}

fn is_shortened(whole: Area, parts: &[(Area, Area)]) -> bool {
    let cell_count = |area: Area| {
        let count = |axis| u64::from(area.lines(axis).count());
        count(Axis::Row) * count(Axis::Column)
    };
    let left: u64 = parts.iter().map(|&(before, _)| cell_count(before)).sum();
    left < cell_count(whole)
}

fn offsets_in(whole: Area, part: Area) -> impl Iterator<Item = CellOffset> {
    cells_of(part).map(move |cell| offset_in(whole, cell))
}
