//! Cells that a step puts back, and what is left of them after other people's
//! edits.

use std::rc::Rc;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, CellPos, LineShift};

use crate::cell_block::{CellBlock, CellOffset};
use crate::change::{Change, Undo};
use crate::edits::workbook::area_of_block;
use crate::ids::SheetId;
use crate::style_runs::StyleRuns;

/// How the edit wrote the cells. Its undo writes them the same way, because the
/// `change` event and the size of what is sent depend on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WrittenAs {
    /// One operation for each cell. The block has one column, and each piece is
    /// one cell.
    SingleCells,
    /// The cells of a range, one block for all.
    Range,
}

/// Cells that an edit of someone else left together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeptPiece {
    /// Where the first cell is in the block.
    pub offset: CellOffset,
    /// Where the cells are now.
    pub area: Area,
}

/// What someone else did to a sheet that formulas read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormulaFollow {
    /// Rows or columns, in the order in which they were edited.
    Lines {
        sheet: SheetId,
        /// The name that the formulas use for the sheet.
        sheet_name: Rc<str>,
        edits: Vec<LineShift>,
    },
    Renamed {
        from: Rc<str>,
        to: Rc<str>,
    },
}

/// What the cells get back.
#[derive(Clone, Debug)]
pub enum KeptContent {
    Block(Rc<CellBlock>),
    /// Only styles. Runs keep a coloured column of a million rows small.
    Styles(Rc<StyleRuns>),
}

/// The content is never changed, only what is left of it, so a copy is cheap.
#[derive(Clone, Debug)]
pub struct KeptCells {
    pub(super) sheet: SheetId,
    pub(super) content: KeptContent,
    pub(super) written_as: WrittenAs,
    pub(super) pieces: Vec<KeptPiece>,
    pub(super) follows: Vec<FormulaFollow>,
}

impl KeptContent {
    fn has_formulas(&self) -> bool {
        match self {
            Self::Block(block) => block
                .content()
                .is_some_and(|cells| cells.formula_count() > 0),
            Self::Styles(_) => false,
        }
    }

    fn byte_length(&self) -> usize {
        match self {
            Self::Block(block) => block.byte_length(),
            Self::Styles(styles) => size_of_val(styles.runs()),
        }
    }
}

impl KeptPiece {
    const fn whole(area: Area) -> Self {
        Self {
            offset: CellOffset { row: 0, column: 0 },
            area,
        }
    }

    /// The part of the piece that is at `area` now, which lies in it.
    const fn part(self, area: Area) -> Self {
        let (first, start) = (self.area.first(), area.first());

        Self {
            offset: CellOffset {
                row: self.offset.row + (start.row.index() - first.row.index()),
                column: self.offset.column + (start.col.index() - first.col.index()),
            },
            area,
        }
    }

    fn cell_count(self) -> u64 {
        let count = |axis| u64::from(self.area.lines(axis).count());
        count(Axis::Row) * count(Axis::Column)
    }
}

impl KeptCells {
    /// What an undo writes, in its order. `None` when it does anything else than
    /// write cells.
    #[must_use]
    pub fn of_undo(undo: Undo) -> Option<Vec<Self>> {
        let changes = undo.into_changes().into_iter();
        let kept = changes.map(|change| match change {
            Change::Cells {
                sheet,
                first,
                block,
            } => {
                let area = area_of_block(first, block.size())?;
                Self::of_range(sheet, area, *block)
            }
            Change::ScatteredCells { sheet, cells } => {
                let (places, block) = cells.into_parts();
                Self::of_single_cells(sheet, &places, block)
            }
            Change::Styles { sheet, styles } => Some(Self::of_styles(sheet, styles)),
            Change::ClearCells(_)
            | Change::Shift { .. }
            | Change::CutToSheet { .. }
            | Change::Grow { .. }
            | Change::Shrink { .. }
            | Change::Permute { .. }
            | Change::Objects(_) => None,
        });

        kept.collect()
    }

    /// `None` when the area doesn't have the size of the block.
    #[must_use]
    pub fn of_range(sheet: SheetId, area: Area, block: CellBlock) -> Option<Self> {
        let size = block.size();
        let fits = area.lines(Axis::Row).count() == size.rows.get()
            && area.lines(Axis::Column).count() == size.columns.get();

        fits.then(|| {
            let content = KeptContent::Block(Rc::new(block));
            Self::new(
                sheet,
                content,
                WrittenAs::Range,
                vec![KeptPiece::whole(area)],
            )
        })
    }

    #[must_use]
    pub fn of_styles(sheet: SheetId, styles: StyleRuns) -> Self {
        let whole = KeptPiece::whole(styles.area());
        let content = KeptContent::Styles(Rc::new(styles));
        Self::new(sheet, content, WrittenAs::Range, vec![whole])
    }

    /// Row `i` of the block goes to place `i`. `None` when there aren't as many
    /// places, or the block has more columns.
    #[must_use]
    pub fn of_single_cells(sheet: SheetId, places: &[CellPos], block: CellBlock) -> Option<Self> {
        let size = block.size();
        let fits = size.columns.get() == 1 && usize_from_u32(size.rows.get()) == places.len();
        let pieces = (0..).zip(places).map(|(row, &place)| KeptPiece {
            offset: CellOffset { row, column: 0 },
            area: Area::new(place, place),
        });

        fits.then(|| {
            let content = KeptContent::Block(Rc::new(block));
            Self::new(sheet, content, WrittenAs::SingleCells, pieces.collect())
        })
    }

    const fn new(
        sheet: SheetId,
        content: KeptContent,
        written_as: WrittenAs,
        pieces: Vec<KeptPiece>,
    ) -> Self {
        Self {
            sheet,
            content,
            written_as,
            pieces,
            follows: Vec::new(),
        }
    }

    #[must_use]
    pub const fn sheet(&self) -> &SheetId {
        &self.sheet
    }

    #[must_use]
    pub const fn content(&self) -> &KeptContent {
        &self.content
    }

    #[must_use]
    pub const fn written_as(&self) -> WrittenAs {
        self.written_as
    }

    #[must_use]
    pub fn pieces(&self) -> &[KeptPiece] {
        &self.pieces
    }

    /// What the formulas of the block must follow, in this order.
    #[must_use]
    pub fn follows(&self) -> &[FormulaFollow] {
        &self.follows
    }

    /// The memory of all cells, also of those that are left out since.
    #[must_use]
    pub fn byte_length(&self) -> usize {
        self.content.byte_length()
    }

    #[must_use]
    pub fn cell_count(&self) -> u64 {
        self.pieces.iter().map(|piece| piece.cell_count()).sum()
    }

    /// Someone else inserted, deleted or moved rows or columns of `sheet`.
    pub fn follow_lines(&mut self, sheet: &SheetId, sheet_name: &Rc<str>, edit: LineShift) {
        if self.sheet == *sheet {
            let moved = self.pieces.iter().flat_map(|piece| {
                let parts = edit.split(piece.area).into_iter();
                parts.map(|(before, after)| KeptPiece {
                    area: after,
                    ..piece.part(before)
                })
            });
            self.pieces = moved.collect();
        }

        if self.content.has_formulas() {
            add_lines(&mut self.follows, sheet, sheet_name, edit);
        }
    }

    /// Someone else gave a sheet another name.
    pub fn follow_new_name(&mut self, from: &Rc<str>, to: &Rc<str>) {
        if self.content.has_formulas() {
            self.follows.push(FormulaFollow::Renamed {
                from: Rc::clone(from),
                to: Rc::clone(to),
            });
        }
    }

    /// What is left without the cells of `holes` on that sheet.
    #[must_use]
    pub fn without(&self, sheet: &SheetId, holes: &[Area]) -> Self {
        let mut left = self.clone();
        if self.sheet != *sheet {
            return left;
        }

        left.pieces = self
            .pieces
            .iter()
            .flat_map(|piece| {
                let areas = piece.area.without_all(holes).into_iter();
                areas.map(|area| piece.part(area))
            })
            .collect();
        left
    }
}

/// Edits of one sheet join, so that each formula is read once for all of them.
/// Edits of other sheets between them don't matter to its references. A new
/// name for a sheet does.
fn add_lines(follows: &mut Vec<FormulaFollow>, edited: &SheetId, name: &Rc<str>, edit: LineShift) {
    for follow in follows.iter_mut().rev() {
        match follow {
            FormulaFollow::Renamed { .. } => break,
            FormulaFollow::Lines {
                sheet,
                sheet_name,
                edits,
            } if sheet == edited && sheet_name == name => {
                edits.push(edit);
                return;
            }
            FormulaFollow::Lines { .. } => {}
        }
    }

    follows.push(FormulaFollow::Lines {
        sheet: edited.clone(),
        sheet_name: Rc::clone(name),
        edits: vec![edit],
    });
}

#[cfg(test)]
mod tests;
