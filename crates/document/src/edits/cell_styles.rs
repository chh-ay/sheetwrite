use rustc_hash::FxHashMap;
use sheetwrite_base::number_conversion::usize_from_u32;

use crate::cell_block::BlockSize;
use crate::edits::cell_input::{size_of_rows, CellInputs};
use crate::record::{Fields, Input, Record};
use crate::style::{Style, CELL_FORMATS_MAX};

/// A style for each cell of a block. In JSON, `styles` gives each one a name, and
/// `cellStyles` has the names in the shape of `values`.
#[derive(Clone, Debug)]
pub struct CellStyles {
    pub(super) styles: Vec<Style>,
    size: BlockSize,
    /// Row by row, the place in `styles`. `None` leaves the style of the cell alone.
    places: Vec<Option<usize>>,
}

impl CellStyles {
    pub(super) const fn size(&self) -> BlockSize {
        self.size
    }

    /// Down one column after the other. `None` leaves the style of the cell alone.
    pub(super) fn places(&self) -> impl Iterator<Item = Option<usize>> + '_ {
        let columns = usize_from_u32(self.size.columns.get());
        (0..columns).flat_map(move |column| {
            let below = self.places.iter().skip(column).step_by(columns);
            below.copied()
        })
    }

    pub(super) fn read(fields: &Fields<'_, '_>, values: Option<&CellInputs>) -> Self {
        let NamedStyles { places, styles } = fields.read("styles", NamedStyles::read);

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

            Self {
                styles,
                size: size.unwrap_or(BlockSize::ONE_CELL),
                places: places.of_cells(input),
            }
        })
    }
}

struct NamedStyles {
    places: PlacesByName,
    styles: Vec<Style>,
}

#[derive(Default)]
struct PlacesByName(FxHashMap<String, usize>);

impl NamedStyles {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let mut places = PlacesByName::default();
        let mut styles = Vec::new();
        input.each_member(CELL_FORMATS_MAX, |name, style| {
            if places.0.insert(name.to_owned(), styles.len()).is_some() {
                style.explain(|| "is there twice".to_owned());
            }
            styles.push(Style::read(style));
        });

        Self { places, styles }
    }
}

impl PlacesByName {
    /// Row by row.
    fn of_cells(&self, input: &mut Input<'_, '_>) -> Vec<Option<usize>> {
        let mut places = Vec::new();
        input.each_entry(usize::MAX, |row| {
            row.each_entry(usize::MAX, |cell| places.push(self.of_cell(cell)));
        });
        places
    }

    fn of_cell(&self, cell: &mut Input<'_, '_>) -> Option<usize> {
        if cell.is_null() {
            return None;
        }

        let name = cell.string();
        let place = self.0.get(name.as_ref()).copied();
        if place.is_none() {
            cell.explain(|| format!("is \"{name}\", and styles has no such name"));
        }
        place
    }
}
