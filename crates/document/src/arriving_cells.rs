//! The cells of a document on their way in. Their blocks come in any order, and no sheet gets one
//! before all of them are there and fit together.

use std::collections::BTreeMap;

use sheetwrite_base::a1_notation::read_written_area;
use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{Area, Axis, CellPos, Col, Row};

use crate::address::A1Reference;
use crate::areas::first_overlap;
use crate::block_area::area_of_block;
use crate::cell_block::bytes::ReadError;
use crate::cell_block::{BlockCell, BlockFormula, CellBlock};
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
    last_cell: Option<CellPos>,
}

/// All cells of a sheet. No two blocks share one, and each style is in the document's list.
#[derive(Debug)]
pub struct SheetCells {
    pub sheet_id: SheetId,
    pub blocks: Vec<(CellPos, CellBlock)>,
    /// The last row and the last column with content, with a format of a cell's own, or that a
    /// formula fills. `None` for a sheet without any.
    pub last_cell: Option<CellPos>,
}

impl ArrivingCells {
    /// `cells_max` counts blank cells and those that formulas fill, too: a few bytes can
    /// describe a huge block.
    #[must_use]
    pub fn of(head: &DocumentHead, cells_max: u32) -> Self {
        let sheets = head.sheets.0.iter().map(|sheet| ArrivingSheet {
            sheet_id: sheet.sheet_id.clone(),
            name: sheet.name.clone(),
            blocks: sheet.cells.0.iter().map(|&first| (first, None)).collect(),
            last_cell: None,
        });
        Self {
            sheets: sheets.collect(),
            style_count: head.styles.0.len(),
            cells_max,
            cells_left: cells_max,
        }
    }

    /// [`Self::add`] with the id of the sheet and the first cell as they are written, such as
    /// `A2`.
    ///
    /// # Errors
    ///
    /// As [`Self::add`].
    pub fn add_written(
        &mut self,
        sheet_id: &str,
        first: &str,
        bytes: &[u8],
    ) -> Result<(), Box<Problem>> {
        let Some(id) = SheetId::new(sheet_id) else {
            return Err(invalid(format!(
                "The document has no sheet \"{sheet_id}\"."
            )));
        };
        let area = read_written_area(first);
        let Some(cell) = area.filter(|own| own.first() == own.last()) else {
            return Err(invalid(format!(
                "\"{first}\" is no cell. Write it like A2."
            )));
        };
        self.add(&id, cell.first(), bytes)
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
        if let Some((cell, fault)) = first_fault(&block, area, self.style_count) {
            return Err(invalid(format!("{} {fault}.", written(name, cell))));
        }

        self.cells_left -= u32_from_usize(block.counted_cells());
        let own = last_used_cell(&block, area);
        sheet.last_cell = sheet.last_cell.into_iter().chain(own).reduce(farther);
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
            last_cell: self.last_cell,
        })
    }
}

/// The first cell that no workbook can have, and the rest of a sentence that starts with it.
fn first_fault(block: &CellBlock, area: Area, style_count: usize) -> Option<(Area, String)> {
    let fault_of_content = || {
        let mut cells = block.content()?.columns().flatten().enumerate();
        cells.find_map(|(position, cell)| {
            let of_area = if let BlockCell::Formula(formula) = cell {
                fault_of_formula(cell_at(area, position), formula)
            } else {
                None
            };
            Some((position, of_area.or_else(|| fault_of(cell))?))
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
    let cell = cell_at(area, position);
    Some((Area::new(cell, cell), fault))
}

fn fault_of(cell: BlockCell<'_>) -> Option<String> {
    CellInput::from_block(cell).map_or_else(
        || Some("is marked as not loaded, and a document can't hold that".to_owned()),
        |input| input.fault(),
    )
}

/// What is wrong with the cells that it fills.
fn fault_of_formula(cell: CellPos, formula: BlockFormula<'_>) -> Option<String> {
    let size = formula.array_area().or_else(|| formula.held_spill());
    if size.is_some_and(|own| area_of_block(cell, own).is_none()) {
        return Some("fills cells past Excel's last row or column".to_owned());
    }

    let of_others = formula.filled_results().into_iter().flatten();
    let fault = formula
        .saved()
        .into_iter()
        .chain(of_others)
        .find_map(fault_of)?;
    Some(format!("has a saved result that {fault}"))
}

/// What a formula fills can go past the block.
fn last_used_cell(block: &CellBlock, area: Area) -> Option<CellPos> {
    let contents = block.content().into_iter().flat_map(|own| own.columns());
    let with_content = contents
        .flatten()
        .enumerate()
        .filter(|(_, cell)| !matches!(cell, BlockCell::Blank))
        .map(|(position, _)| cell_at(area, position));
    let styles = block.styles().into_iter().flat_map(|own| own.columns());
    let with_format = styles
        .flatten()
        .enumerate()
        .filter(|(_, style)| **style != 0)
        .map(|(position, _)| cell_at(area, position));
    let formulas = block.content().into_iter().flat_map(|own| own.formulas());
    let filled = formulas.filter_map(|(position, formula)| {
        let size = formula.array_area().or_else(|| formula.held_spill())?;
        let own = area_of_block(cell_at(area, usize_from_u32(position)), size)?;
        Some(own.last())
    });
    with_content
        .chain(with_format)
        .chain(filled)
        .reduce(farther)
}

fn farther(one: CellPos, other: CellPos) -> CellPos {
    CellPos {
        row: one.row.max(other.row),
        col: one.col.max(other.col),
    }
}

/// The cells of a block go down one column after the other.
fn cell_at(area: Area, position: usize) -> CellPos {
    let (rows, columns) = (area.lines(Axis::Row), area.lines(Axis::Column));
    let place = u32_from_usize(position);
    let in_area = "the area has the size of the block";
    CellPos {
        row: Row::new(rows.first() + place % rows.count()).expect(in_area),
        col: Col::new(columns.first() + place / rows.count()).expect(in_area),
    }
}

fn written(sheet: &SheetName, area: Area) -> A1Reference {
    A1Reference::new(Some(sheet.as_str()), area)
}

fn invalid(message: String) -> Box<Problem> {
    Box::new(Problem::new(ProblemCode::InvalidDocument, message))
}

#[cfg(test)]
mod tests;
