use std::num::NonZeroU32;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, CellPos, Cut, Shift};

use crate::cell_block::CellBlock;
use crate::ids::SheetId;
use crate::record::{Fields, Input, ObjectWriter, Record};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetArea {
    pub sheet_id: SheetId,
    pub area: Area,
}

impl Record for SheetArea {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["sheetId", "first", "last"]);
        Self {
            sheet_id: fields.field("sheetId"),
            area: Area::new(fields.field("first"), fields.field("last")),
        }
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        object.field("sheetId", &self.sheet_id);
        object.field("first", &self.area.first());
        object.field("last", &self.area.last());
        object.close();
    }
}

/// Entry `i` is the old position of the row that ends at position `i`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowOrder(Vec<u32>);

impl RowOrder {
    #[must_use]
    pub fn from_permutation(order: Vec<u32>) -> Option<Self> {
        let mut is_placed = vec![false; order.len()];
        for &row in &order {
            let placed = is_placed.get_mut(usize_from_u32(row))?;
            if std::mem::replace(placed, true) {
                return None;
            }
        }

        Some(Self(order))
    }

    #[must_use]
    pub fn as_slice(&self) -> &[u32] {
        &self.0
    }
}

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
    /// A count, not the new size: when two people grow a sheet at once, it gets
    /// the lines of both.
    Grow {
        sheet: SheetId,
        axis: Axis,
        count: NonZeroU32,
    },
    Shrink {
        sheet: SheetId,
        axis: Axis,
        count: NonZeroU32,
    },
    Permute {
        area: SheetArea,
        order: RowOrder,
    },
    Cells {
        sheet: SheetId,
        first: CellPos,
        block: Box<CellBlock>,
    },
    ScatteredCells {
        sheet: SheetId,
        cells: ScatteredCells,
    },
    Item(ItemChange),
}

/// `None` removes the item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemChange {
    Name {
        /// `None` for the whole workbook.
        scope: Option<SheetId>,
        name: String,
        target: Option<NameTarget>,
    },
    Table {
        id: String,
        table: Option<Table>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameTarget {
    Area(SheetArea),
    Formula(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub name: String,
    pub place: SheetArea,
    pub has_header_row: bool,
    pub has_totals_row: bool,
    /// One for each column of `place`, in that order.
    pub columns: Vec<TableColumn>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableColumn {
    pub id: String,
    pub name: String,
}

/// The reverse change, then tables, names and cells: each is written in terms
/// of the ones before it.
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
