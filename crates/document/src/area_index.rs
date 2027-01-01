//! Finds the areas that meet another one without going through all of them.

use sheetwrite_base::{Area, Axis};

/// Areas of one sheet.
#[derive(Debug, Default)]
pub(crate) struct AreaIndex(Vec<OfOneHeight>);

/// Areas of about the same height, by their first row. One tall area would otherwise make every
/// question go through all the low ones below its first row.
#[derive(Debug)]
struct OfOneHeight {
    /// Of the tallest that belongs here. The next lower heights go to half of it.
    rows_max: u32,
    areas: Vec<Area>,
}

impl FromIterator<Area> for AreaIndex {
    fn from_iter<I: IntoIterator<Item = Area>>(areas: I) -> Self {
        let rows_max = |area: &Area| area.lines(Axis::Row).count().next_power_of_two();
        let mut all: Vec<Area> = areas.into_iter().collect();
        all.sort_unstable_by_key(|area| {
            let first = area.first();
            (rows_max(area), first.row.index(), first.col.index())
        });
        let heights = all.chunk_by(|one, next| rows_max(one) == rows_max(next));
        let groups = heights.map(|own| OfOneHeight {
            rows_max: rows_max(&own[0]),
            areas: own.to_vec(),
        });
        Self(groups.collect())
    }
}

impl AreaIndex {
    pub(crate) fn all(&self) -> impl Iterator<Item = Area> + '_ {
        self.0.iter().flat_map(|own| own.areas.iter().copied())
    }

    pub(crate) fn meeting(&self, area: Area) -> impl Iterator<Item = Area> + '_ {
        self.near(area).filter(move |own| own.intersects(area))
    }

    /// The areas that have to be looked at.
    fn near(&self, area: Area) -> impl Iterator<Item = Area> + '_ {
        let [first, last] = [area.first(), area.last()].map(|cell| cell.row.index());
        self.0.iter().flat_map(move |own| {
            let row_of = |one: &Area| one.first().row.index();
            let start = own
                .areas
                .partition_point(|one| row_of(one) + own.rows_max <= first);
            let end = own.areas.partition_point(|one| row_of(one) <= last);
            own.areas[start..end].iter().copied()
        })
    }
}

#[cfg(test)]
mod tests;
