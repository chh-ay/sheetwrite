pub(crate) mod after_earlier_lines;
mod line_order;
pub(crate) mod passed_edits;
pub(crate) mod row_sort;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{CellPos, Cut, Shift};

use self::row_sort::RowSort;
use crate::cell_block::CellBlock;
use crate::document::{Document, DocumentChanges, DocumentRefusal};
use crate::ids::SheetId;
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

/// One step on the document, applied here and sent to peers.
#[derive(Clone, Debug)]
pub enum Change {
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
    Cells {
        sheet: SheetId,
        first: CellPos,
        block: Box<CellBlock>,
    },
    ScatteredCells {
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
    /// Tabs, settings of sheets and objects, which change together.
    Document(DocumentChanges),
}

impl Change {
    /// Why its sheets can't take it. What a change may do with tabs and objects is asked
    /// when it's made.
    pub fn check_sheets(&self, document: &Document) -> Result<(), DocumentRefusal> {
        match self {
            Self::CutToSheet { source, target, .. } => {
                document.check_has_cells(source)?;
                document.check_has_cells(target)
            }
            Self::Shift { sheet, .. }
            | Self::Cells { sheet, .. }
            | Self::ScatteredCells { sheet, .. }
            | Self::Styles { sheet, .. } => document.check_has_cells(sheet),
            Self::Permute(sort) => document.check_has_cells(sort.sheet_id()),
            Self::ClearCells(cells) => document.check_has_cells(&cells.sheet_id),
            Self::Document(changes) => changes
                .settings
                .iter()
                .filter(|(_, change)| change.is_about_cells())
                .try_for_each(|(sheet_id, _)| document.check_has_cells(sheet_id)),
        }
    }

    /// Whether cells get other places or the document beside them changes. The changes
    /// after it are written in terms of what it leaves.
    #[must_use]
    pub const fn is_structural(&self) -> bool {
        match self {
            Self::Shift { .. } | Self::CutToSheet { .. } | Self::Permute(_) | Self::Document(_) => {
                true
            }
            Self::Cells { .. }
            | Self::ScatteredCells { .. }
            | Self::ClearCells(_)
            | Self::Styles { .. } => false,
        }
    }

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
pub struct Undo(Vec<Change>);

impl Undo {
    #[must_use]
    pub const fn new(changes: Vec<Change>) -> Self {
        Self(changes)
    }

    #[must_use]
    pub fn changes(&self) -> &[Change] {
        &self.0
    }

    #[must_use]
    pub fn into_changes(self) -> Vec<Change> {
        self.0
    }
}

#[cfg(test)]
mod tests;
