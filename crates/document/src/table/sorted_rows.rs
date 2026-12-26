use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Row;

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

    /// The order that brings each row back.
    #[must_use]
    pub fn reversed(&self) -> Self {
        let mut back: Vec<_> = (0..).zip(&self.0).collect();
        back.sort_unstable_by_key(|&(_, &before)| before);
        Self(back.into_iter().map(|(place, _)| place).collect())
    }
}

/// The rows of an area in a new order, as a sort leaves them.
#[derive(Clone, Debug)]
pub struct SortedRows {
    area: Area,
    /// Entry `i` is the new position of the row that was at position `i`.
    places: Vec<u32>,
    places_before: Vec<u32>,
}

impl SortedRows {
    /// `None` when the order doesn't name each row of the area.
    #[must_use]
    pub fn new(area: Area, order: &RowOrder) -> Option<Self> {
        let places_before = order.as_slice().to_vec();
        if usize_from_u32(area.lines(Axis::Row).count()) != places_before.len() {
            return None;
        }

        let mut places = vec![0; places_before.len()];
        for (place, &before) in (0..).zip(&places_before) {
            *places.get_mut(usize_from_u32(before))? = place;
        }

        Some(Self {
            area,
            places,
            places_before,
        })
    }

    pub(crate) fn there(&self) -> RowPlaces<'_> {
        RowPlaces {
            area: self.area,
            places: &self.places,
            places_back: &self.places_before,
        }
    }
}

/// Where a sort, or its undo, puts the rows of an area.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RowPlaces<'a> {
    area: Area,
    places: &'a [u32],
    places_back: &'a [u32],
}

impl RowPlaces<'_> {
    pub(crate) const fn area(self) -> Area {
        self.area
    }

    pub(crate) const fn reversed(self) -> Self {
        Self {
            area: self.area,
            places: self.places_back,
            places_back: self.places,
        }
    }

    /// Where cells inside the sorted area are now; `None` when their rows don't
    /// follow each other any more.
    pub(crate) fn place_of(self, cells: Area) -> Option<Area> {
        let first_sorted_row = self.area.first().row.index();
        let start = usize_from_u32(cells.first().row.index() - first_sorted_row);
        let count = usize_from_u32(cells.lines(Axis::Row).count());

        let places = self.places.get(start..start + count)?;
        let first_place = *places.first()?;
        if !places
            .iter()
            .zip(first_place..)
            .all(|(&place, next)| place == next)
        {
            return None;
        }

        let first_row = first_sorted_row + first_place;
        let last_row = first_row + cells.lines(Axis::Row).count() - 1;

        Some(Area::new(
            CellPos {
                row: Row::new(first_row)?,
                col: cells.first().col,
            },
            CellPos {
                row: Row::new(last_row)?,
                col: cells.last().col,
            },
        ))
    }
}
