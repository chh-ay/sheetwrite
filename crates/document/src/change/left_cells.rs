//! What is left of a change to cells when some of its cells can't be written any more.

use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_base::{Area, Axis, CellPos};

use super::after_earlier_lines::AfterEarlier;
use super::{Change, ScatteredCells};
use crate::block_area::{area_of_block, cells_of, offset_in, size_of};
use crate::cell_block::builder::BlockError;
use crate::cell_block::{BlockSize, CellBlock, CellOffset};
use crate::ids::SheetId;
use crate::sheet_area::SheetArea;
use crate::style_runs::StyleRuns;

/// The change goes on without these cells of its sheet, and nothing has moved.
struct Without<'a>(&'a [Area]);

impl Change {
    /// What is left without the cells in `areas`. A change that isn't only to cells stays
    /// whole.
    ///
    /// # Errors
    ///
    /// When there is no room for the cells that are left.
    pub(crate) fn without(&self, areas: &[Area]) -> Result<AfterEarlier, BlockError> {
        Without(areas).left_of(self)
    }
}

impl LeftCells for Without<'_> {
    fn parts(&self, _sheet: &SheetId, area: Area) -> Vec<(Area, Area)> {
        let parts = area.without_all(self.0).into_iter();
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

    /// A change that isn't only to cells stays whole.
    fn left_of(&self, change: &Change) -> Result<AfterEarlier, BlockError> {
        match change {
            Change::Cells {
                sheet,
                first,
                block,
            } => self.cells(sheet, *first, block),
            Change::ScatteredCells { sheet, cells } | Change::FollowedFormulas { sheet, cells } => {
                self.scattered_cells(change, sheet, cells)
            }
            Change::ClearCells(area) => Ok(self.cleared_cells(area)),
            Change::Styles { sheet, styles } => self.styles(sheet, styles),
            Change::Shift { .. }
            | Change::CutToSheet { .. }
            | Change::Permute(_)
            | Change::Document(_)
            | Change::FollowedObjects(_) => Ok(AfterEarlier::whole(Some(change.clone()))),
        }
    }

    fn cells(
        &self,
        sheet: &SheetId,
        first: CellPos,
        block: &CellBlock,
    ) -> Result<AfterEarlier, BlockError> {
        let size = block.size();
        let whole = area_of_block(first, size).ok_or(BlockError::TooLarge)?;
        let parts = self.parts(sheet, whole);

        let mut changes = Vec::with_capacity(parts.len());
        for &(before, after) in &parts {
            let places: Vec<_> = offsets_in(whole, before).collect();
            let part = block.selected(size_of(before), &places, &mut |text| {
                self.formula(sheet, text)
            })?;
            changes.push(Change::Cells {
                sheet: sheet.clone(),
                first: after.first(),
                block: Box::new(part),
            });
        }

        Ok(AfterEarlier::of(changes, is_shortened(whole, &parts)))
    }

    /// `change` says which kind it stays.
    fn scattered_cells(
        &self,
        change: &Change,
        sheet: &SheetId,
        cells: &ScatteredCells,
    ) -> Result<AfterEarlier, BlockError> {
        let count = cells.places().len();
        let mut rows = Vec::with_capacity(count);
        let mut places = Vec::with_capacity(count);
        for (row, &place) in (0..).zip(cells.places()) {
            if let [(_, after)] = self.parts(sheet, Area::new(place, place)).as_slice() {
                rows.push(CellOffset { row, column: 0 });
                places.push(after.first());
            }
        }
        if places.is_empty() {
            return Ok(AfterEarlier::NoLongerFits);
        }

        let is_shortened = places.len() < count;
        let size = BlockSize::new(u32_from_usize(places.len()), 1).ok_or(BlockError::TooLarge)?;
        let block = cells
            .block()
            .selected(size, &rows, &mut |text| self.formula(sheet, text))?;
        let left = ScatteredCells::new(places, block);

        let rest = left.map(|own| {
            let sheet_id = sheet.clone();
            if matches!(change, Change::FollowedFormulas { .. }) {
                Change::FollowedFormulas {
                    sheet: sheet_id,
                    cells: own,
                }
            } else {
                Change::ScatteredCells {
                    sheet: sheet_id,
                    cells: own,
                }
            }
        });

        Ok(AfterEarlier::of(rest.into_iter().collect(), is_shortened))
    }

    fn cleared_cells(&self, area: &SheetArea) -> AfterEarlier {
        let parts = self.parts(&area.sheet_id, area.area);
        let is_shortened = is_shortened(area.area, &parts);
        let changes = parts.into_iter().map(|(_, after)| {
            Change::ClearCells(SheetArea {
                sheet_id: area.sheet_id.clone(),
                area: after,
            })
        });

        AfterEarlier::of(changes.collect(), is_shortened)
    }

    fn styles(&self, sheet: &SheetId, styles: &StyleRuns) -> Result<AfterEarlier, BlockError> {
        let whole = styles.area();
        let parts = self.parts(sheet, whole);

        let mut changes = Vec::with_capacity(parts.len());
        for &(before, after) in &parts {
            let of_each_cell = cells_of(whole).zip(styles.styles());
            let inside = of_each_cell.filter(|(cell, _)| before.contains(*cell));
            let part = StyleRuns::new(after, inside.map(|(_, style)| style));
            changes.push(Change::Styles {
                sheet: sheet.clone(),
                styles: part.ok_or(BlockError::TooLarge)?,
            });
        }

        Ok(AfterEarlier::of(changes, is_shortened(whole, &parts)))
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
