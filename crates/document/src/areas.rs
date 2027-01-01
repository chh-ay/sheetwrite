use std::collections::BTreeMap;

use sheetwrite_base::{Area, Axis, CellPos};

use crate::record::{write_list, Input, Record};

/// The cells of a link, a rule or a protected range: 1 to 1,024 areas, none of them
/// overlapping.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Areas(Vec<Area>);

impl Areas {
    pub const COUNT_MAX: usize = 1_024;

    #[must_use]
    pub fn new(areas: Vec<Area>) -> Option<Self> {
        let is_valid = (1..=Self::COUNT_MAX).contains(&areas.len()) && !has_overlap(&areas);
        is_valid.then_some(Self(areas))
    }

    /// Moves the only area; several stay as they are.
    pub(crate) const fn move_only(&mut self, to: Area) {
        if let [only] = self.0.as_mut_slice() {
            *only = to;
        }
    }

    #[must_use]
    pub fn as_slice(&self) -> &[Area] {
        &self.0
    }

    /// The cell that the formulas of a rule are written for.
    pub(crate) fn first_cell(&self) -> CellPos {
        self.0.first().map_or(CellPos::A1, |area| area.first())
    }

    pub(crate) fn meet(&self, other: &Self) -> bool {
        let mut own = self.0.iter();

        own.any(|area| other.0.iter().any(|taken| taken.intersects(*area)))
    }

    /// `None` when they overlap.
    pub(crate) fn joined_with(&self, other: &Self) -> Option<Self> {
        let pieces = self.0.iter().chain(&other.0);

        Self::new(joined(pieces.copied()))
    }

    /// As [`Self::replaced`] joins them.
    pub(crate) fn of_pieces(pieces: Vec<Area>) -> Option<Self> {
        let areas = joined(pieces);

        (!areas.is_empty()).then_some(Self(areas))
    }

    /// The cells that `pieces` makes of each area, in as few areas as joining
    /// neighbours gives. `None` when no cell is left. The pieces must not
    /// overlap, as those of one edit never do. They can be too many: the caller
    /// asks [`Self::are_too_many`].
    pub(crate) fn replaced<I>(&self, pieces: impl Fn(Area) -> I) -> Option<Self>
    where
        I: IntoIterator<Item = Area>,
    {
        Self::of_pieces(self.0.iter().copied().flat_map(pieces).collect())
    }

    pub(crate) const fn are_too_many(&self) -> bool {
        self.0.len() > Self::COUNT_MAX
    }
}

fn has_overlap(areas: &[Area]) -> bool {
    if areas.len() < 2 {
        return false;
    }

    let mut by_first_cell = areas.to_vec();
    by_first_cell.sort_unstable_by_key(|area| area.first());
    first_overlap(by_first_cell).is_some()
}

/// Two areas with a cell in common. They have to come in the order of their first cells, and then
/// each is compared only with those that it can still meet.
pub(crate) fn first_overlap(areas: impl IntoIterator<Item = Area>) -> Option<[Area; 2]> {
    // By first column. No two of these have a column in common: one that ends above the next
    // area goes when that one needs its columns.
    let mut lowest: BTreeMap<u32, Area> = BTreeMap::new();
    for area in areas {
        let columns = area.lines(Axis::Column);
        while let Some((&column, &above)) = lowest.range(..=columns.last()).next_back() {
            if !above.lines(Axis::Column).meets(columns) {
                break;
            }
            if above.last().row >= area.first().row {
                return Some([above, area]);
            }
            lowest.remove(&column);
        }
        lowest.insert(columns.first(), area);
    }

    None
}

fn joined(pieces: impl IntoIterator<Item = Area>) -> Vec<Area> {
    let mut areas = Vec::new();
    for piece in pieces {
        add_joined(&mut areas, piece);
    }

    areas
}

/// Joining can make an area that fits another one, so it is tried again.
fn add_joined(areas: &mut Vec<Area>, piece: Area) {
    let mut added = piece;
    while let Some((position, union)) = areas
        .iter()
        .enumerate()
        .find_map(|(position, area)| Some((position, union(*area, added)?)))
    {
        areas.remove(position);
        added = union;
    }

    areas.push(added);
}

/// The area that two neighbours fill together, if they fill one.
fn union(one: Area, other: Area) -> Option<Area> {
    let fills_one = |axis: Axis| {
        let (first, second) = (one.lines(axis), other.lines(axis));
        let across = axis.other();
        one.lines(across) == other.lines(across)
            && (first.last() + 1 == second.first() || second.last() + 1 == first.first())
    };

    if !fills_one(Axis::Row) && !fills_one(Axis::Column) {
        return None;
    }

    let (start, end) = if one.first() < other.first() {
        (one, other)
    } else {
        (other, one)
    };

    Some(Area::new(start.first(), end.last()))
}

impl Record for Areas {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let areas = input.list(Self::COUNT_MAX);
        input.checked(Self::new(areas), || Self(Vec::new()))
    }

    fn write(&self, out: &mut String) {
        write_list(out, &self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sheetwrite_base::{Col, Row};

    fn area([row, column, rows, columns]: [u32; 4]) -> Area {
        let cell = |row, column| CellPos {
            row: Row::new(row).unwrap(),
            col: Col::new(column).unwrap(),
        };
        Area::new(
            cell(row, column),
            cell(row + rows - 1, column + columns - 1),
        )
    }

    /// Few areas on a small sheet, so that about half of the lists overlap.
    #[test]
    fn an_overlap_is_found_just_as_by_comparing_every_pair() {
        let mut state = 0x2545_F491_u32;
        let mut below = |limit: u32| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state % limit
        };

        let mut found = [0; 2];
        for _ in 0..4_000 {
            let count = 2 + below(5);
            let areas: Vec<_> = (0..count)
                .map(|_| area([below(12), below(12), 1 + below(6), 1 + below(6)]))
                .collect();
            let mut pairs = areas
                .iter()
                .enumerate()
                .flat_map(|(place, one)| areas[place + 1..].iter().map(move |other| (one, other)));
            let expected = pairs.any(|(one, other)| one.intersects(*other));

            assert_eq!(has_overlap(&areas), expected, "{areas:?}");
            found[usize::from(expected)] += 1;
        }
        assert!(found.iter().all(|&count| count > 400), "{found:?}");
    }
}
