use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::JsonKind;

use crate::cell_block::{BlockSize, CellOffset};
use crate::edits::cell_input::{name_of, size_of_rows, CellInputs};
use crate::record::{Fields, Input, Record};
use crate::style::{Style, CELL_FORMATS_MAX};

/// A style for each cell of a block. In JSON, `styles` is the list of them, and
/// `cellStyles` has the places in it, in the shape of `values`.
#[derive(Clone, Debug)]
pub struct CellStyles {
    /// `None` takes the cell's own format away, so it shows that of its row or column.
    pub(super) styles: Vec<Option<Style>>,
    size: BlockSize,
    /// Row by row, the place in `styles`. `None` leaves the style of the cell alone.
    places: Vec<Option<usize>>,
}

impl CellStyles {
    pub(super) const fn size(&self) -> BlockSize {
        self.size
    }

    pub(super) fn place(&self, at: CellOffset) -> Option<usize> {
        let columns = usize_from_u32(self.size.columns.get());
        let position = usize_from_u32(at.row) * columns + usize_from_u32(at.column);
        self.places.get(position).copied()?
    }

    pub(super) fn read(fields: &Fields<'_, '_>, values: Option<&CellInputs>) -> Self {
        let styles = fields.read("styles", |input| input.list(CELL_FORMATS_MAX));

        fields.read("cellStyles", |input| {
            let size = size_of_rows(&mut input.copy(), "cellStyles");
            let expected = match values {
                None => size,
                Some(CellInputs::Block(block)) => Some(block.size()),
                Some(CellInputs::One(_) | CellInputs::Nothing) => None,
            };
            if size != expected {
                input.explain(|| "needs as many rows and cells as values".to_owned());
            }

            let places = places_in_styles(input, styles.len());
            Self {
                styles,
                size: size.unwrap_or(BlockSize::ONE_CELL),
                places,
            }
        })
    }
}

/// Row by row.
fn places_in_styles(input: &mut Input<'_, '_>, style_count: usize) -> Vec<Option<usize>> {
    let mut places = Vec::new();
    input.each_entry(usize::MAX, |row| {
        row.each_entry(usize::MAX, |cell| {
            places.push(place_in_styles(cell, style_count))
        });
    });
    places
}

fn place_in_styles(cell: &mut Input<'_, '_>, style_count: usize) -> Option<usize> {
    match cell.kind() {
        Some(JsonKind::Null) => None,
        Some(JsonKind::Number) => {
            let place = usize_from_u32(u32::read(cell));
            if place >= style_count {
                cell.explain(|| {
                    format!("is {place}, and styles has {style_count} entries, counted from 0")
                });
            }
            Some(place)
        }
        other => {
            let given = name_of(other);
            cell.explain(|| format!("is {given}, and takes a place in styles, such as 0, or null"));
            None
        }
    }
}
