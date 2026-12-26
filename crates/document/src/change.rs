pub(crate) mod after_earlier_lines;
mod left_cells;
mod line_order;
pub(crate) mod passed_edits;
pub(crate) mod row_sort;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, CellPos, Cut, Shift};

use self::row_sort::RowSort;
use crate::block_area::{area_of_block, cells_not_left_alone, cells_of_lines};
use crate::cell_block::CellBlock;
use crate::document::{DocumentChanges, DocumentRefusal};
use crate::ids::SheetId;
use crate::object::change::ObjectKey;
use crate::sheet_area::SheetArea;
use crate::style_runs::StyleRuns;

/// Cells anywhere on a sheet: row `i` of a block with one column goes to place
/// `i`. An undo puts back formulas all over a sheet with it.
#[derive(Clone, Debug)]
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

/// A block and the cells that it fills.
#[derive(Clone, Debug)]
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
#[derive(Clone, Debug)]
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
#[derive(Clone, Debug)]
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
    pub(crate) const fn sheet_id(&self) -> &SheetId {
        match self {
            Self::Block { sheet, .. }
            | Self::ScatteredCells { sheet, .. }
            | Self::FollowedFormulas { sheet, .. }
            | Self::Styles { sheet, .. } => sheet,
            Self::ClearCells(cells) => &cells.sheet_id,
        }
    }

    pub(crate) fn written_areas(&self) -> Vec<Area> {
        match self {
            Self::Block { cells, .. } => vec![cells.area()],
            Self::ScatteredCells { cells, .. } | Self::FollowedFormulas { cells, .. } => {
                let places = cells.places().iter();
                places.map(|&at| Area::new(at, at)).collect()
            }
            Self::ClearCells(cells) => vec![cells.area],
            Self::Styles { styles, .. } => vec![styles.area()],
        }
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

    /// What a cut, a sort or a shift of cells puts in another place. Empty for whole lines,
    /// which take their cells along.
    pub(crate) fn moved_areas(&self) -> Vec<SheetArea> {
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
            } => vec![on_sheet(sheet, cut.source()), on_sheet(sheet, cut.target())],
            Self::CutToSheet {
                source,
                target,
                cut,
            } => vec![
                on_sheet(source, cut.source()),
                on_sheet(target, cut.target()),
            ],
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

    /// Whether other cells are in the places of the sheet after the change.
    #[must_use]
    pub const fn moves_cells(&self) -> bool {
        matches!(self, Self::Move(_))
    }

    /// Of the cells and styles. Everything else in a change is small.
    fn byte_length(&self) -> usize {
        let held = match self {
            Self::Cells(cells) => cells.byte_length(),
            Self::Move(_) | Self::Document(_) => 0,
        };
        size_of::<Self>() + held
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
    /// The engine can't make this kind of change. It never works.
    NotMadeHere,
}

/// The reverse change, then objects and cells: each is written in terms of the
/// ones before it.
#[derive(Clone, Debug, Default)]
pub struct Undo {
    changes: Vec<Change>,
    /// Every new edit asks it of all steps.
    byte_length: usize,
}

impl Undo {
    #[must_use]
    pub fn new(changes: Vec<Change>) -> Self {
        let byte_length = changes.iter().map(Change::byte_length).sum();
        Self {
            changes,
            byte_length,
        }
    }

    #[must_use]
    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    /// About the memory that it takes.
    #[must_use]
    pub const fn byte_length(&self) -> usize {
        self.byte_length
    }

    /// Somebody else has changed this object since.
    pub(crate) fn leave_out(&mut self, key: &ObjectKey) {
        for change in &mut self.changes {
            if let Change::Document(changes) = change {
                changes.objects.remove(key);
            }
        }
        self.changes.retain(|change| {
            !matches!(change, Change::Document(changes) if *changes == DocumentChanges::default())
        });
    }

    #[must_use]
    pub fn into_changes(self) -> Vec<Change> {
        self.changes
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
