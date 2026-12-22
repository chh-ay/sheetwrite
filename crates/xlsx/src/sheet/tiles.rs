use rustc_hash::FxHashMap;
use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{CellError, CellPos, Col, Row};
use sheetwrite_document::{
    BlockError, BlockParts, BlockSize, CellBlock, CellBlockBuilder, CellOffset, CellSource,
    NewFormula, TextId,
};

use crate::error::Result;

const TILE_ROWS: u32 = 1024;
const TILE_COLUMNS: u32 = 16;
const TILE_SIZE: Option<BlockSize> = BlockSize::new(TILE_ROWS, TILE_COLUMNS);

/// Cells of a sheet, to put at `first`. Cells the file doesn't have are blank with style 0.
#[derive(Debug)]
pub struct PlacedBlock {
    pub first: CellPos,
    pub block: CellBlock,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Value<'a> {
    Blank,
    Number(f64),
    Bool(bool),
    Error(CellError),
    Text(&'a str),
    /// A text and its number in the shared strings.
    Shared(u32, &'a str),
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Formula<'a> {
    pub(super) text: &'a str,
    pub(super) held_spill: Option<BlockSize>,
}

/// The blocks of one band of rows. A block exists once a cell in it does, so a sheet with few
/// cells far apart takes little memory.
#[derive(Debug, Default)]
pub(super) struct Tiles {
    band: u32,
    /// By column, one for each `TILE_COLUMNS`.
    open: Vec<Option<Tile>>,
    /// The leftmost block is last.
    finished: Vec<PlacedBlock>,
}

#[derive(Debug)]
struct Tile {
    builder: CellBlockBuilder,
    /// The shared strings this block already has.
    shared: FxHashMap<u32, TextId>,
}

impl Tiles {
    pub(super) fn start_row(&mut self, row: Row) {
        let band = row.index().div_euclid(TILE_ROWS);
        if band != self.band {
            self.finish_band();
            self.band = band;
        }
    }

    pub(super) fn finish_band(&mut self) {
        let first_row = Row::new(self.band * TILE_ROWS);
        for (index, slot) in (0..).zip(&mut self.open) {
            let first_column = Col::new(index * TILE_COLUMNS);
            let (Some(tile), Some(row), Some(column)) = (slot.take(), first_row, first_column)
            else {
                continue;
            };

            self.finished.push(PlacedBlock {
                first: CellPos { row, col: column },
                block: tile.builder.finish(),
            });
        }

        self.finished.reverse();
    }

    pub(super) fn take_finished(&mut self) -> Option<PlacedBlock> {
        self.finished.pop()
    }

    /// Sets a cell of the row started last.
    pub(super) fn set(
        &mut self,
        at: CellPos,
        style: u32,
        value: Value<'_>,
        formula: Option<Formula<'_>>,
    ) -> Result<()> {
        let column = at.col.index();
        let index = usize_from_u32(column.div_euclid(TILE_COLUMNS));
        if self.open.len() <= index {
            self.open.resize_with(index + 1, || None);
        }

        let slot = &mut self.open[index];
        let tile = match slot {
            Some(tile) => tile,
            None => slot.insert(Tile::new()?),
        };

        let offset = CellOffset {
            row: at.row.index().rem_euclid(TILE_ROWS),
            column: column.rem_euclid(TILE_COLUMNS),
        };

        let source = tile.source(value)?;
        let content = match formula {
            Some(new) => tile.formula(new, source)?,
            None => source,
        };

        tile.builder.set_content(offset, content)?;
        tile.builder.set_style(offset, style)?;
        Ok(())
    }
}

impl Tile {
    fn new() -> Result<Self> {
        let size = TILE_SIZE.ok_or(BlockError::TooLarge)?;
        Ok(Self {
            builder: CellBlockBuilder::new(size, BlockParts::ContentAndStyles)?,
            shared: FxHashMap::default(),
        })
    }

    fn source(&mut self, value: Value<'_>) -> Result<CellSource> {
        Ok(match value {
            Value::Blank => CellSource::Blank,
            Value::Number(number) => CellSource::Number(number),
            Value::Bool(is_true) => CellSource::Bool(is_true),
            Value::Error(error) => CellSource::Error(error),
            Value::Text(text) => CellSource::Text(self.builder.add_text(text)?),
            Value::Shared(index, text) => {
                let known = self.shared.get(&index).copied();
                let id = known.map_or_else(|| self.builder.add_text(text), Ok)?;
                if known.is_none() {
                    self.shared.insert(index, id);
                }

                CellSource::Text(id)
            }
        })
    }

    fn formula(&mut self, formula: Formula<'_>, result: CellSource) -> Result<CellSource> {
        let text = self.builder.add_text(formula.text)?;
        let id = self.builder.add_formula(NewFormula {
            text,
            held_spill: formula.held_spill,
            saved: Some(result),
        })?;

        Ok(CellSource::Formula(id))
    }
}
