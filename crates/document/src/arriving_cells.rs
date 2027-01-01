//! The cells of a document on their way in. Their blocks come in any order, and no sheet gets one
//! before all of them are there and fit together.

use std::collections::BTreeMap;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, CellPos};

use crate::address::A1Reference;
use crate::areas::first_overlap;
use crate::block_area::{area_of_block, cells_of};
use crate::cell_block::bytes::ReadError;
use crate::cell_block::CellBlock;
use crate::document_head::DocumentHead;
use crate::edits::cell_input::CellInput;
use crate::edits::received_block::unreadable;
use crate::ids::SheetId;
use crate::problem::{Problem, ProblemCode};
use crate::sheet_name::SheetName;

#[derive(Debug)]
pub struct ArrivingCells {
    sheets: Vec<ArrivingSheet>,
    /// How many styles the document lists. Cells name them by their place, counted from 1.
    style_count: usize,
    cells_max: u32,
    cells_left: u32,
}

#[derive(Debug)]
struct ArrivingSheet {
    sheet_id: SheetId,
    name: SheetName,
    /// By their first cells, as the head lists them. `None` until one is there.
    blocks: BTreeMap<CellPos, Option<CellBlock>>,
}

/// All cells of a sheet. No two blocks share one, and each style is in the document's list.
#[derive(Debug)]
pub struct SheetCells {
    pub sheet_id: SheetId,
    pub blocks: Vec<(CellPos, CellBlock)>,
}

impl ArrivingCells {
    /// `cells_max` counts blank cells, too: a few bytes can describe a huge blank block.
    #[must_use]
    pub fn of(head: &DocumentHead, cells_max: u32) -> Self {
        let sheets = head.sheets.0.iter().map(|sheet| ArrivingSheet {
            sheet_id: sheet.sheet_id.clone(),
            name: sheet.name.clone(),
            blocks: sheet.cells.0.iter().map(|&first| (first, None)).collect(),
        });
        Self {
            sheets: sheets.collect(),
            style_count: head.styles.0.len(),
            cells_max,
            cells_left: cells_max,
        }
    }

    /// # Errors
    ///
    /// Why the document can't be opened with this block.
    pub fn add(
        &mut self,
        sheet_id: &SheetId,
        first: CellPos,
        bytes: &[u8],
    ) -> Result<(), Box<Problem>> {
        let sheets = &mut self.sheets;
        let Some(sheet) = sheets.iter_mut().find(|own| own.sheet_id == *sheet_id) else {
            let id = sheet_id.as_str();
            return Err(invalid(format!("The document has no sheet \"{id}\".")));
        };
        let name = &sheet.name;
        let start = written(name, Area::new(first, first));
        let Some(place) = sheet.blocks.get_mut(&first) else {
            let message = format!("The document lists no block of cells that starts at {start}.");
            return Err(invalid(message));
        };
        if place.is_some() {
            return Err(invalid(format!("The cells at {start} came twice.")));
        }

        let block = CellBlock::from_bytes(bytes, self.cells_left).map_err(|error| {
            if error == ReadError::TooLarge {
                let message = format!("The document has more than {} cells.", self.cells_max);
                return Box::new(Problem::new(ProblemCode::TooManyCells, message));
            }
            let (_, reason) = unreadable(error);
            invalid(format!("The block of cells at {start} {reason}."))
        })?;
        let Some(area) = area_of_block(first, block.size()) else {
            let message = format!("The cells at {start} go past Excel's last row or column.");
            return Err(invalid(message));
        };
        let content = block.content();
        if content.is_some_and(|own| !own.has_one_cell_for_each_formula()) {
            let fault = "has a formula without a cell, or one that two cells share";
            return Err(invalid(format!("The block of cells at {start} {fault}.")));
        }
        if let Some((cell, fault)) = first_fault(&block, area, self.style_count) {
            return Err(invalid(format!("{} {fault}.", written(name, cell))));
        }

        self.cells_left -= block.size().cell_count().expect("its cells were counted");
        *place = Some(block);
        Ok(())
    }

    /// # Errors
    ///
    /// The first cells that haven't come, or that came in two blocks.
    pub fn finish(self) -> Result<Vec<SheetCells>, Box<Problem>> {
        self.sheets.into_iter().map(ArrivingSheet::finish).collect()
    }
}

impl ArrivingSheet {
    fn finish(self) -> Result<SheetCells, Box<Problem>> {
        let mut blocks = Vec::with_capacity(self.blocks.len());
        let mut areas = Vec::with_capacity(self.blocks.len());
        for (first, place) in self.blocks {
            let Some(block) = place else {
                let start = written(&self.name, Area::new(first, first));
                return Err(invalid(format!("The cells from {start} on are missing.")));
            };
            areas.extend(area_of_block(first, block.size()));
            blocks.push((first, block));
        }

        if let Some([one, other]) = first_overlap(areas) {
            let (above, below) = (written(&self.name, one), written(&self.name, other));
            let message = format!("The blocks {above} and {below} have cells in common.");
            return Err(invalid(message));
        }
        Ok(SheetCells {
            sheet_id: self.sheet_id,
            blocks,
        })
    }
}

/// The first cell that no workbook can have, and the rest of a sentence that starts with it.
fn first_fault(block: &CellBlock, area: Area, style_count: usize) -> Option<(Area, String)> {
    let fault_of_content = || {
        let mut cells = block.content()?.columns().flatten().enumerate();
        cells.find_map(|(position, cell)| {
            let fault = CellInput::from_block(cell).map_or_else(
                || Some("is marked as not loaded, and a document can't hold that".to_owned()),
                |input| input.fault(),
            );
            Some((position, fault?))
        })
    };
    let fault_of_style = || {
        let mut styles = block.styles()?.columns().flatten().enumerate();
        styles.find_map(|(position, &style)| {
            (usize_from_u32(style) > style_count).then(|| {
                let fault = format!("has the style {style}, and the document lists {style_count}");
                (position, fault)
            })
        })
    };

    let (position, fault) = fault_of_content().or_else(fault_of_style)?;
    let cell = cells_of(area)
        .nth(position)
        .expect("the area has the size of the block");
    Some((Area::new(cell, cell), fault))
}

fn written(sheet: &SheetName, area: Area) -> A1Reference {
    A1Reference::new(Some(sheet.as_str()), area)
}

fn invalid(message: String) -> Box<Problem> {
    Box::new(Problem::new(ProblemCode::InvalidDocument, message))
}

#[cfg(test)]
mod tests;
