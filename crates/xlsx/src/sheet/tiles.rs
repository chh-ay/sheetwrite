use std::collections::VecDeque;

use rustc_hash::FxHashMap;
use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::value::CellError;
use sheetwrite_document::cells::BlockError;
use sheetwrite_document::cells::BlockParts;
use sheetwrite_document::cells::BlockSize;
use sheetwrite_document::cells::CellBlock;
use sheetwrite_document::cells::CellBlockBuilder;
use sheetwrite_document::cells::CellOffset;
use sheetwrite_document::cells::CellSource;
use sheetwrite_document::cells::NewFormula;
use sheetwrite_document::cells::TextId;

use crate::error::Result;

const TILE_COLUMNS: u32 = 16;
/// A block takes its full size at once, and one wide row starts 1,024 of them. So the first block
/// in its columns is small, and each that fills up is followed by one of twice the rows.
const TILE_ROWS_MIN: u32 = 16;
const TILE_ROWS_MAX: u32 = 1024;

/// Cells of a sheet, to put at `first`. Cells the file doesn't have are blank with style 0.
#[derive(Debug)]
pub struct PlacedBlock {
    pub first: CellPos,
    pub block: CellBlock,
    /// The cells without a value of their own that the file has with format 0: a formula fills
    /// them, or their column has another format. In `block` they look like cells the file doesn't
    /// have.
    pub plain_blanks: Vec<CellPos>,
    /// What the file saved in the cells that a formula fills, if
    /// [`WorkbookReader::keep_filled_values`](crate::workbook::WorkbookReader::keep_filled_values) asked for
    /// it. In `block` they are blank, because their values belong to the formula. As large as
    /// `block`, and `None` without such a value.
    pub filled: Option<CellBlock>,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Value<'a> {
    Blank,
    Number(f64),
    Bool(bool),
    Error(CellError),
    Text(&'a str),
    Shared(u32, &'a str),
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Formula<'a> {
    pub(super) text: &'a str,
    pub(super) held_spill: Option<BlockSize>,
}

/// The blocks being filled. One exists once a cell in it does, so a sheet with few cells far apart
/// takes little memory.
#[derive(Debug, Default)]
pub(super) struct Tiles {
    strips: Vec<Strip>,
    finished: VecDeque<PlacedBlock>,
}

#[derive(Debug)]
struct Strip {
    open: Option<Tile>,
    next_row_count: u32,
}

#[derive(Debug)]
struct Tile {
    first: CellPos,
    row_count: u32,
    cell_count: u32,
    size: BlockSize,
    content: Content,
    plain_blanks: Vec<CellPos>,
    filled: Option<Content>,
}

#[derive(Debug)]
struct Content {
    builder: CellBlockBuilder,
    /// The shared strings this block already has.
    shared: FxHashMap<u32, TextId>,
}

impl Tiles {
    pub(super) fn finish(&mut self) {
        let last = self.strips.iter_mut().filter_map(Strip::finish);
        self.finished.extend(last);
    }

    pub(super) fn take_finished(&mut self) -> Option<PlacedBlock> {
        self.finished.pop_front()
    }

    pub(super) fn set_plain_blank(&mut self, at: CellPos) -> Result<()> {
        self.change_tile(at, |tile| {
            tile.cell_count += 1;
            tile.plain_blanks.push(at);
            Ok(())
        })
    }

    /// Keeps what the file saved in a cell that a formula fills.
    pub(super) fn set_filled(&mut self, at: CellPos, value: Value<'_>) -> Result<()> {
        self.change_tile(at, |tile| tile.set_filled(at, value))
    }

    /// Sets a cell. Its row is the one of the cell before or further down.
    pub(super) fn set(
        &mut self,
        at: CellPos,
        style: u32,
        value: Value<'_>,
        formula: Option<Formula<'_>>,
    ) -> Result<()> {
        self.change_tile(at, |tile| tile.set(at, style, value, formula))
    }

    /// Changes the open block that `at` belongs to. One that ends above it is finished.
    fn change_tile(
        &mut self,
        at: CellPos,
        change: impl FnOnce(&mut Tile) -> Result<()>,
    ) -> Result<()> {
        let index = usize_from_u32(at.col.index().div_euclid(TILE_COLUMNS));
        if self.strips.len() <= index {
            self.strips.resize_with(index + 1, Strip::default);
        }

        let strip = &mut self.strips[index];
        if strip.open.as_ref().is_some_and(|tile| !tile.reaches(at)) {
            self.finished.extend(strip.finish());
        }

        change(match &mut strip.open {
            Some(tile) => tile,
            None => strip.open.insert(Tile::new(at, strip.next_row_count)?),
        })
    }
}

impl Default for Strip {
    fn default() -> Self {
        Self {
            open: None,
            next_row_count: TILE_ROWS_MIN,
        }
    }
}

impl Strip {
    fn finish(&mut self) -> Option<PlacedBlock> {
        let tile = self.open.take()?;
        let is_well_used = tile.cell_count >= tile.row_count;
        self.next_row_count = if is_well_used {
            TILE_ROWS_MAX.min(tile.row_count * 2)
        } else {
            TILE_ROWS_MIN
        };

        Some(PlacedBlock {
            first: tile.first,
            block: tile.content.builder.finish(),
            plain_blanks: tile.plain_blanks,
            filled: tile.filled.map(|content| content.builder.finish()),
        })
    }
}

impl Tile {
    /// Starts at the row of `at`, its first cell, and ends with the sheet at the latest.
    fn new(at: CellPos, row_count_max: u32) -> Result<Self> {
        let rows_left = Axis::Row.length() - at.row.index();
        let row_count = row_count_max.min(rows_left);
        let size = BlockSize::new(row_count, TILE_COLUMNS).ok_or(BlockError::TooLarge)?;
        let first_column = at.col.index() - at.col.index().rem_euclid(TILE_COLUMNS);

        Ok(Self {
            first: CellPos {
                row: at.row,
                col: Col::new(first_column).ok_or(BlockError::OutsideBlock)?,
            },
            row_count,
            cell_count: 0,
            size,
            content: Content::new(size, BlockParts::ContentAndStyles)?,
            plain_blanks: Vec::new(),
            filled: None,
        })
    }

    const fn reaches(&self, at: CellPos) -> bool {
        at.row.index() < self.first.row.index() + self.row_count
    }

    const fn offset_of(&self, at: CellPos) -> CellOffset {
        CellOffset {
            row: at.row.index() - self.first.row.index(),
            column: at.col.index() - self.first.col.index(),
        }
    }

    fn set(
        &mut self,
        at: CellPos,
        style: u32,
        value: Value<'_>,
        formula: Option<Formula<'_>>,
    ) -> Result<()> {
        let offset = self.offset_of(at);
        self.cell_count += 1;

        let source = self.content.source(value)?;
        let content = match formula {
            Some(new) => self.content.formula(new, source)?,
            None => source,
        };

        self.content.builder.set_content(offset, content)?;
        self.content.builder.set_style(offset, style)?;
        Ok(())
    }

    fn set_filled(&mut self, at: CellPos, value: Value<'_>) -> Result<()> {
        let offset = self.offset_of(at);
        let content = match &mut self.filled {
            Some(content) => content,
            None => self
                .filled
                .insert(Content::new(self.size, BlockParts::Content)?),
        };

        let source = content.source(value)?;
        content.builder.set_content(offset, source)?;
        Ok(())
    }
}

impl Content {
    fn new(size: BlockSize, parts: BlockParts) -> Result<Self> {
        Ok(Self {
            builder: CellBlockBuilder::new(size, parts)?,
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
