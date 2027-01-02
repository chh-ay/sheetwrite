pub(crate) mod after_earlier_lines;
pub(crate) mod earlier_move;
pub(crate) mod edit_part;
mod left_cells;
mod line_order;
pub(crate) mod passed_edits;
pub(crate) mod row_sort;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, CellPos, Col, Cut, LineShift, Lines, Row, Shift};

use self::row_sort::RowSort;
use crate::block_area::{area_of_block, cells_not_left_alone, cells_of_lines};
use crate::cell_block::builder::{BlockError, BlockParts};
use crate::cell_block::CellBlock;
use crate::document::{Document, DocumentChanges, DocumentRefusal};
use crate::ids::SheetId;
use crate::sheet_area::SheetArea;
use crate::style_runs::StyleRuns;

/// Cells anywhere on a sheet: row `i` of a block with one column goes to place
/// `i`. An undo puts back formulas all over a sheet with it.
#[derive(Clone, Debug, PartialEq)]
pub struct ScatteredCells {
    places: Vec<CellPos>,
    block: Box<CellBlock>,
}

impl ScatteredCells {
    #[must_use]
    pub fn new(places: Vec<CellPos>, block: CellBlock) -> Option<Self> {
        let size = block.size();
        let has_a_place_for_each_row =
            size.columns.get() == 1 && usize_from_u32(size.rows.get()) == places.len();

        has_a_place_for_each_row.then(|| Self {
            places,
            block: Box::new(block),
        })
    }

    #[must_use]
    pub fn places(&self) -> &[CellPos] {
        &self.places
    }

    #[must_use]
    pub const fn block(&self) -> &CellBlock {
        &self.block
    }

    #[must_use]
    pub fn into_parts(self) -> (Vec<CellPos>, CellBlock) {
        (self.places, *self.block)
    }
}

/// Gets a formula and its cell, and returns `None` for one that stays.
pub type RespellFormula<'r> = dyn Fn(&SheetId, CellPos, &str) -> Option<String> + 'r;

/// A block and the cells that it fills.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockCells {
    area: Area,
    block: Box<CellBlock>,
}

impl BlockCells {
    /// `None` unless the block has the size of the area.
    #[must_use]
    pub fn new(area: Area, block: CellBlock) -> Option<Self> {
        let placed = Self::at(area.first(), block)?;
        (placed.area == area).then_some(placed)
    }

    /// `None` when it goes past the largest sheet.
    #[must_use]
    pub fn at(first: CellPos, block: CellBlock) -> Option<Self> {
        let area = area_of_block(first, block.size())?;
        Some(Self {
            area,
            block: Box::new(block),
        })
    }

    #[must_use]
    pub const fn area(&self) -> Area {
        self.area
    }

    #[must_use]
    pub const fn block(&self) -> &CellBlock {
        &self.block
    }

    #[must_use]
    pub fn into_block(self) -> Box<CellBlock> {
        self.block
    }
}

/// One step on the document, applied here and sent to peers.
#[derive(Clone, Debug)]
pub enum Change {
    Cells(CellChange),
    Move(MoveChange),
    /// Tabs, settings of sheets and objects, which change together.
    Document(DocumentChanges),
}

/// It writes into cells and leaves all of them in their places.
#[derive(Clone, Debug, PartialEq)]
pub enum CellChange {
    Block {
        sheet: SheetId,
        cells: BlockCells,
    },
    ScatteredCells {
        sheet: SheetId,
        cells: ScatteredCells,
    },
    /// Formulas whose text changes only because what they name has moved. It belongs to a
    /// move, so it asks no lock and nobody has written there.
    FollowedFormulas {
        sheet: SheetId,
        cells: ScatteredCells,
    },
    /// Empties the cells and keeps their styles.
    ClearCells(SheetArea),
    /// Gives each cell its own style and keeps the content.
    Styles {
        sheet: SheetId,
        styles: StyleRuns,
    },
}

/// Afterwards, other cells are in the places of the sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MoveChange {
    Shift {
        sheet: SheetId,
        shift: Shift,
    },
    CutToSheet {
        source: SheetId,
        target: SheetId,
        cut: Cut,
    },
    Permute(RowSort),
}

impl MoveChange {
    /// Why its sheets have no cells to move.
    ///
    /// # Errors
    ///
    /// When one of them is a dashboard.
    pub fn check_sheets(&self, document: &Document) -> Result<(), DocumentRefusal> {
        match self {
            Self::CutToSheet { source, target, .. } => {
                document.check_has_cells(source)?;
                document.check_has_cells(target)
            }
            Self::Shift { sheet, .. } => document.check_has_cells(sheet),
            Self::Permute(sort) => document.check_has_cells(sort.sheet_id()),
        }
    }
}

impl From<CellChange> for Change {
    fn from(cells: CellChange) -> Self {
        Self::Cells(cells)
    }
}

impl From<MoveChange> for Change {
    fn from(moved: MoveChange) -> Self {
        Self::Move(moved)
    }
}

impl CellChange {
    /// # Errors
    ///
    /// When there is no room for the texts.
    pub(crate) fn respell_formulas(
        &mut self,
        respell: &RespellFormula<'_>,
    ) -> Result<(), BlockError> {
        match self {
            Self::Block { sheet, cells } => {
                let first = cells.area.first();
                cells.block.respell_formulas(&|at, text| {
                    let cell = CellPos {
                        row: Row::new(first.row.index() + at.row)?,
                        col: Col::new(first.col.index() + at.column)?,
                    };
                    respell(sheet, cell, text)
                })
            }
            Self::ScatteredCells { sheet, cells } | Self::FollowedFormulas { sheet, cells } => {
                let ScatteredCells { places, block } = cells;
                block.respell_formulas(&|at, text| {
                    respell(sheet, places[usize_from_u32(at.row)], text)
                })
            }
            Self::ClearCells(_) | Self::Styles { .. } => Ok(()),
        }
    }

    pub(crate) const fn sheet_id(&self) -> &SheetId {
        match self {
            Self::Block { sheet, .. }
            | Self::ScatteredCells { sheet, .. }
            | Self::FollowedFormulas { sheet, .. }
            | Self::Styles { sheet, .. } => sheet,
            Self::ClearCells(cells) => &cells.sheet_id,
        }
    }

    pub(crate) const fn parts(&self) -> BlockParts {
        match self {
            Self::Block { cells, .. } => cells.block().parts(),
            Self::ScatteredCells { cells, .. } | Self::FollowedFormulas { cells, .. } => {
                cells.block().parts()
            }
            Self::ClearCells(_) => BlockParts::Content,
            Self::Styles { .. } => BlockParts::Styles,
        }
    }

    /// What it writes as content and what it writes as styles. One change if it writes only one.
    pub(crate) fn split(&self) -> Vec<Self> {
        match self {
            Self::Block { sheet, cells } => {
                let blocks = cells.block().split().into_iter();
                blocks
                    .map(|part| Self::Block {
                        sheet: sheet.clone(),
                        cells: BlockCells {
                            area: cells.area,
                            block: Box::new(part),
                        },
                    })
                    .collect()
            }
            Self::ScatteredCells { sheet, cells } => {
                let blocks = cells.block().split().into_iter();
                blocks
                    .map(|part| Self::ScatteredCells {
                        sheet: sheet.clone(),
                        cells: ScatteredCells {
                            places: cells.places.clone(),
                            block: Box::new(part),
                        },
                    })
                    .collect()
            }
            Self::FollowedFormulas { .. } | Self::ClearCells(_) | Self::Styles { .. } => {
                vec![self.clone()]
            }
        }
    }

    pub(crate) fn written_areas(&self) -> Vec<Area> {
        match self {
            Self::Block { cells, .. } => vec![cells.area()],
            Self::ScatteredCells { cells, .. } | Self::FollowedFormulas { cells, .. } => {
                columns_of(cells.places())
            }
            Self::ClearCells(cells) => vec![cells.area],
            Self::Styles { styles, .. } => styles.styled_areas(),
        }
    }

    /// Whether it gives cells a format.
    pub(crate) fn has_styles(&self) -> bool {
        let block = match self {
            Self::Block { cells, .. } => cells.block(),
            Self::ScatteredCells { cells, .. } | Self::FollowedFormulas { cells, .. } => {
                cells.block()
            }
            Self::ClearCells(_) => return false,
            Self::Styles { .. } => return true,
        };
        block.styles().is_some()
    }

    fn byte_length(&self) -> usize {
        match self {
            Self::Block { cells, .. } => cells.block().byte_length(),
            Self::ScatteredCells { cells, .. } | Self::FollowedFormulas { cells, .. } => {
                size_of_val(cells.places()) + cells.block().byte_length()
            }
            Self::Styles { styles, .. } => size_of_val(styles.runs()),
            Self::ClearCells(_) => 0,
        }
    }
}

/// Cells below each other become one area.
fn columns_of(places: &[CellPos]) -> Vec<Area> {
    let mut sorted = places.to_vec();
    sorted.sort_unstable_by_key(|at| (at.col.index(), at.row.index()));
    sorted.dedup();
    let columns =
        sorted.chunk_by(|at, below| at.col == below.col && at.row.index() + 1 == below.row.index());
    columns
        .map(|cells| Area::new(cells[0], cells[cells.len() - 1]))
        .collect()
}

impl MoveChange {
    /// Also for a cut inside of one sheet.
    #[must_use]
    pub fn cut_between(source: &SheetId, target: &SheetId, cut: Cut) -> Self {
        if source == target {
            Self::Shift {
                sheet: source.clone(),
                shift: Shift::Cut(cut),
            }
        } else {
            Self::CutToSheet {
                source: source.clone(),
                target: target.clone(),
                cut,
            }
        }
    }

    pub(crate) fn reversed(&self) -> Self {
        match self {
            Self::Shift { sheet, shift } => Self::Shift {
                sheet: sheet.clone(),
                shift: shift.reversed(),
            },
            Self::CutToSheet {
                source,
                target,
                cut,
            } => Self::CutToSheet {
                source: target.clone(),
                target: source.clone(),
                cut: cut.reversed(),
            },
            Self::Permute(sort) => Self::Permute(sort.reversed()),
        }
    }

    /// Where an area can change in itself: get longer or shorter, lose cells or be taken apart.
    /// Any other one only follows the move as a whole.
    pub(crate) fn cells_beside(&self) -> Vec<SheetArea> {
        let Self::Shift {
            sheet,
            shift: Shift::Lines(edit),
        } = self
        else {
            return self.moved_areas();
        };
        let (first, last) = match edit {
            // Only an area with this line can reach over the new ones.
            LineShift::Insert(lines) => (lines.first(), lines.first()),
            LineShift::Remove(lines) => (lines.first(), lines.last()),
            LineShift::Move(moved) => {
                let (from, to) = (moved.from(), moved.landing());
                (from.first().min(to.first()), from.last().max(to.last()))
            }
        };
        let lines = Lines::new(edit.axis(), first, last - first + 1);
        let cells = lines.and_then(cells_of_lines);
        cells
            .map(|area| on_sheet(sheet, area))
            .into_iter()
            .collect()
    }

    /// Where each of these cells of a sheet is afterwards. `None` for one that is gone or under
    /// something that was pasted.
    pub(crate) fn cells_after(
        &self,
        sheet: &SheetId,
        cells: &[CellPos],
    ) -> Vec<Option<(SheetId, CellPos)>> {
        let Self::Permute(sort) = self else {
            let after = cells.iter().map(|&cell| self.cell_after(sheet, cell));
            return after.collect();
        };

        let areas = sort.areas();
        let order = sort.order().reversed();
        let first = sort.rows().first();
        let row_after = |cell: CellPos| {
            let own = Area::new(cell, cell);
            if sort.sheet_id() != sheet || !areas.iter().any(|area| area.covers(own)) {
                return Some(cell.row);
            }
            let place = usize_from_u32(cell.row.index() - first);
            Row::new(first + order.as_slice().get(place)?)
        };
        let after = cells.iter().map(|&cell| {
            let row = row_after(cell)?;
            Some((sheet.clone(), CellPos { row, ..cell }))
        });
        after.collect()
    }

    /// For any move but a sort.
    fn cell_after(&self, sheet: &SheetId, cell: CellPos) -> Option<(SheetId, CellPos)> {
        let own = Area::new(cell, cell);
        let stays = || Some((sheet.clone(), cell));
        let (source, target, cut) = match self {
            Self::Permute(_) => return stays(),
            Self::Shift {
                sheet: on,
                shift: Shift::Cut(cut),
            } => (on, on, cut),
            Self::CutToSheet {
                source,
                target,
                cut,
            } => (source, target, cut),
            Self::Shift { sheet: on, shift } => {
                if on != sheet {
                    return stays();
                }
                let after = shift.cells_after(own).first().copied()?;
                return Some((sheet.clone(), after.first()));
            }
        };

        let taken = cut.moved_part(own).filter(|_| source == sheet);
        if let Some(area) = taken {
            return Some((target.clone(), area.first()));
        }
        let is_pasted_over = target == sheet && cut.target().covers(own);
        (!is_pasted_over).then(stays).flatten()
    }

    /// What goes with its lines. A cut deletes nothing, it pastes over its target.
    pub(crate) fn deleted_cells(&self) -> Option<SheetArea> {
        let Self::Shift { sheet, shift } = self else {
            return None;
        };
        let area = match shift {
            Shift::Lines(LineShift::Remove(lines)) => cells_of_lines(*lines)?,
            Shift::Part(part) => {
                let LineShift::Remove(lines) = part.shift() else {
                    return None;
                };
                cells_of_lines(lines)?.intersection(cells_of_lines(part.across())?)?
            }
            Shift::Lines(LineShift::Insert(_) | LineShift::Move(_)) | Shift::Cut(_) => return None,
        };
        Some(on_sheet(sheet, area))
    }

    /// What a cut, a sort or a shift of cells puts in another place. Empty for whole lines,
    /// which take their cells along.
    pub(crate) fn moved_areas(&self) -> Vec<SheetArea> {
        let of_cut = |source, target, cut: &Cut| {
            vec![
                on_sheet(source, cut.source()),
                on_sheet(target, cut.target()),
            ]
        };

        match self {
            Self::Shift {
                shift: Shift::Lines(_),
                ..
            } => Vec::new(),
            Self::Shift {
                sheet,
                shift: Shift::Part(part),
            } => {
                let whole_sheet = cells_of_lines(part.across());
                let pushed = whole_sheet.and_then(|cells| cells_not_left_alone(cells, *part));
                pushed
                    .into_iter()
                    .map(|area| on_sheet(sheet, area))
                    .collect()
            }
            Self::Shift {
                sheet,
                shift: Shift::Cut(cut),
            } => of_cut(sheet, sheet, cut),
            Self::CutToSheet {
                source,
                target,
                cut,
            } => of_cut(source, target, cut),
            Self::Permute(sort) => {
                let areas = sort.areas().into_iter();
                areas.map(|area| on_sheet(sort.sheet_id(), area)).collect()
            }
        }
    }
}

impl Change {
    /// Where cells have another content or place afterwards. Empty for whole lines, which
    /// take their cells along, and for what isn't cells.
    pub(crate) fn touched_areas(&self) -> Vec<SheetArea> {
        match self {
            Self::Cells(cells) => {
                let areas = cells.written_areas().into_iter();
                areas.map(|area| on_sheet(cells.sheet_id(), area)).collect()
            }
            Self::Move(moved) => moved.moved_areas(),
            Self::Document(_) => Vec::new(),
        }
    }

    pub(crate) const fn as_move(&self) -> Option<&MoveChange> {
        match self {
            Self::Move(moved) => Some(moved),
            Self::Cells(_) | Self::Document(_) => None,
        }
    }

    /// Whether other cells are in the places of the sheet after the change.
    #[must_use]
    pub const fn moves_cells(&self) -> bool {
        matches!(self, Self::Move(_))
    }

    /// Whether cells get other places or the document beside them changes. The changes
    /// after it are written in terms of what it leaves.
    #[must_use]
    pub const fn is_structural(&self) -> bool {
        matches!(self, Self::Move(_) | Self::Document(_))
    }
}

/// What the store can't take in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoRoom {
    /// A sheet that loads from a data source keeps this many changed cells
    /// until they are saved.
    UnsavedCells {
        count_max: usize,
    },
    /// The workbook holds as many formulas as it can.
    Formulas,
    /// A cell is too far from the others that its sheet stores.
    FarCell,
    Memory,
}

/// Why changes can't be made. Then none of them is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeRefusal {
    /// It can work later, when changes are saved or memory is free.
    NoRoom(NoRoom),
    /// It can work later, when the sheet is brought back.
    NoSuchSheet(SheetId),
    /// The sheet is too small now.
    OutsideSheet(SheetArea),
    /// Only the style of a cell would change whose content isn't loaded. It can work
    /// later, when the cell is loaded.
    NotLoaded(SheetArea),
    /// The document refuses it, for example a move that would tear a merge apart.
    Document(DocumentRefusal),
    /// This workbook can't make this kind of change. It goes once the engine makes changes of
    /// tabs, and an undo knows every kind of object.
    NotMadeHere,
    /// A mistake of our own, and what it is about, such as "the styles of a copy".
    Fault(&'static str),
}

impl From<BlockError> for ChangeRefusal {
    fn from(error: BlockError) -> Self {
        match error {
            BlockError::TooLarge => Self::NoRoom(NoRoom::Memory),
            BlockError::OutsideBlock => Self::Fault("a cell outside its block"),
            BlockError::PartNotHeld => Self::Fault("a part that a block doesn't hold"),
            BlockError::InvalidContent => Self::Fault("the content of a block"),
        }
    }
}

pub(crate) fn on_sheet(sheet: &SheetId, area: Area) -> SheetArea {
    SheetArea {
        sheet_id: sheet.clone(),
        area,
    }
}

#[cfg(test)]
mod tests;
