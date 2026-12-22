//! What an undo step writes, as an operation that other people receive too.

use std::borrow::Cow;

use rustc_hash::FxHashMap;
use sheetwrite_base::{Axis, Shift};
use sheetwrite_document::{
    BlockCell, BlockError, BlockParts, BlockSize, BlockStyles, CellBlock, CellBlockBuilder,
    CellOffset, CellSource, FormulaFollow, KeptCells, KeptContent, KeptPiece, NewFormula, StyleRun,
    StyleRuns, TextId,
};

use crate::formula_rewrite::{formula_after_shifts, rename_formula_sheet};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

/// What others did, in the form in which formulas follow it.
enum Followed<'f> {
    Lines {
        sheet_name: &'f str,
        is_own_sheet: bool,
        shifts: Vec<Shift>,
    },
    Renamed {
        from: &'f str,
        to: &'f str,
    },
}

enum HeldStyles<'h> {
    None,
    Block(BlockStyles<'h>),
    Runs {
        /// How many cells there are up to the end of each run.
        ends: Vec<u64>,
        runs: &'h [StyleRun],
        row_count: u64,
    },
}

struct CopiedCells<'b> {
    block: CellBlockBuilder,
    known_texts: FxHashMap<Cow<'b, str>, TextId>,
}

impl CellStore {
    /// The cells of one piece, with contents and styles. A part that the step
    /// doesn't hold is read from the sheet now, because an operation has both.
    /// `None` when the sheet doesn't exist.
    pub fn cells_to_send(
        &self,
        kept: &KeptCells,
        piece: KeptPiece,
    ) -> Option<Result<CellBlock, BlockError>> {
        let sheet = self.sheet_with_id(kept.sheet())?;
        Some(self.copy_piece(sheet, kept, piece))
    }

    fn copy_piece(
        &self,
        sheet: SheetHandle,
        kept: &KeptCells,
        piece: KeptPiece,
    ) -> Result<CellBlock, BlockError> {
        let size = BlockSize::new(
            piece.area.lines(Axis::Row).count(),
            piece.area.lines(Axis::Column).count(),
        )
        .ok_or(BlockError::TooLarge)?;

        let (content, styles) = match kept.content() {
            KeptContent::Block(block) => (block.content(), HeldStyles::of_block(block)),
            KeptContent::Styles(runs) => (None, HeldStyles::of_runs(runs)),
        };
        // Runs can leave a cell alone, which then keeps the style it has now.
        let missing = match (content.is_some(), &styles) {
            (true, HeldStyles::Block(_)) => None,
            (true, HeldStyles::None | HeldStyles::Runs { .. }) => Some(BlockParts::Styles),
            (false, HeldStyles::Block(_)) => Some(BlockParts::Content),
            (false, HeldStyles::None | HeldStyles::Runs { .. }) => {
                Some(BlockParts::ContentAndStyles)
            }
        };
        let now = missing
            .map(|parts| self.block_before(sheet, piece.area, parts))
            .transpose()?;
        let content_now = now.as_ref().and_then(CellBlock::content);
        let styles_now = now.as_ref().and_then(CellBlock::styles);

        let followed = followed_by(kept);
        let mut copied = CopiedCells {
            block: CellBlockBuilder::new(size, BlockParts::ContentAndStyles)?,
            known_texts: FxHashMap::default(),
        };

        for at in offsets_of(size) {
            let held_at = CellOffset {
                row: piece.offset.row + at.row,
                column: piece.offset.column + at.column,
            };

            let (cell, follows) = match content {
                Some(held) => (held.cell(held_at), followed.as_slice()),
                None => (content_now.and_then(|held| held.cell(at)), [].as_slice()),
            };
            copied.add(at, cell.ok_or(BlockError::OutsideBlock)?, follows)?;

            let style = styles
                .style(held_at)
                .or_else(|| styles_now.and_then(|held| held.style(at)));
            copied
                .block
                .set_style(at, style.ok_or(BlockError::OutsideBlock)?)?;
        }

        Ok(copied.block.finish())
    }
}

impl<'h> HeldStyles<'h> {
    fn of_block(block: &'h CellBlock) -> Self {
        block.styles().map_or(Self::None, Self::Block)
    }

    fn of_runs(styles: &'h StyleRuns) -> Self {
        let mut end = 0;
        let ends = styles.runs().iter().map(|run| {
            end += run.cell_count;
            end
        });

        Self::Runs {
            ends: ends.collect(),
            runs: styles.runs(),
            row_count: u64::from(styles.area().lines(Axis::Row).count()),
        }
    }

    /// `None` where the step has no style for the cell.
    fn style(&self, at: CellOffset) -> Option<u32> {
        match self {
            Self::None => None,
            Self::Block(styles) => styles.style(at),
            Self::Runs {
                ends,
                runs,
                row_count,
            } => {
                let position = u64::from(at.column) * row_count + u64::from(at.row);
                let run = ends.partition_point(|&end| end <= position);
                runs.get(run)?.style
            }
        }
    }
}

/// Down each column, as a block holds its cells.
fn offsets_of(size: BlockSize) -> impl Iterator<Item = CellOffset> {
    let rows = 0..size.rows.get();
    (0..size.columns.get())
        .flat_map(move |column| rows.clone().map(move |row| CellOffset { row, column }))
}

fn followed_by(kept: &KeptCells) -> Vec<Followed<'_>> {
    let follows = kept.follows().iter().map(|follow| match follow {
        FormulaFollow::Lines {
            sheet,
            sheet_name,
            edits,
        } => Followed::Lines {
            sheet_name,
            is_own_sheet: sheet == kept.sheet(),
            shifts: edits.iter().copied().map(Shift::Lines).collect(),
        },
        FormulaFollow::Renamed { from, to } => Followed::Renamed { from, to },
    });
    follows.collect()
}

fn follow<'t>(held: &'t str, follows: &[Followed<'_>]) -> Cow<'t, str> {
    let mut text = Cow::Borrowed(held);
    for followed in follows {
        let after = match followed {
            Followed::Lines {
                sheet_name,
                is_own_sheet,
                shifts,
            } => formula_after_shifts(&text, sheet_name, *is_own_sheet, shifts),
            Followed::Renamed { from, to } => rename_formula_sheet(&text, from, to),
        };
        text = Cow::Owned(after);
    }
    text
}

impl<'b> CopiedCells<'b> {
    fn add(
        &mut self,
        at: CellOffset,
        cell: BlockCell<'b>,
        follows: &[Followed<'_>],
    ) -> Result<(), BlockError> {
        let source = if let BlockCell::Formula(formula) = cell {
            let text = self.text(follow(formula.text(), follows))?;
            let saved = formula.saved().map(|value| self.value(value));
            CellSource::Formula(self.block.add_formula(NewFormula {
                text,
                held_spill: formula.held_spill(),
                saved: saved.transpose()?,
            })?)
        } else {
            self.value(cell)?
        };

        self.block.set_content(at, source)
    }

    fn value(&mut self, value: BlockCell<'b>) -> Result<CellSource, BlockError> {
        Ok(match value {
            BlockCell::Blank => CellSource::Blank,
            BlockCell::Number(number) => CellSource::Number(number),
            BlockCell::Text(text) => CellSource::Text(self.text(Cow::Borrowed(text))?),
            BlockCell::Bool(is_true) => CellSource::Bool(is_true),
            BlockCell::Error(error) => CellSource::Error(error),
            BlockCell::NotLoaded => CellSource::NotLoaded,
            // A formula's saved result is a value.
            BlockCell::Formula(_) => return Err(BlockError::InvalidContent),
        })
    }

    fn text(&mut self, text: Cow<'b, str>) -> Result<TextId, BlockError> {
        if let Some(known) = self.known_texts.get(&text) {
            return Ok(*known);
        }

        let id = self.block.add_text(&text)?;
        self.known_texts.insert(text, id);
        Ok(id)
    }
}

#[cfg(test)]
mod tests;
