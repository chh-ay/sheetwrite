//! Finds the areas that meet another one without going through all of them.

use sheetwrite_base::Area;

/// Areas of one sheet, by their first row.
#[derive(Debug, Default)]
pub(crate) struct AreaIndex {
    areas: Vec<Area>,
    /// The last row of all the areas up to this one.
    last_rows: Vec<u32>,
}

impl FromIterator<Area> for AreaIndex {
    fn from_iter<I: IntoIterator<Item = Area>>(areas: I) -> Self {
        let mut areas: Vec<Area> = areas.into_iter().collect();
        areas.sort_unstable_by_key(|area| (area.first().row.index(), area.first().col.index()));
        let mut last = 0;
        let last_rows = areas.iter().map(|area| {
            last = last.max(area.last().row.index());
            last
        });
        let last_rows = last_rows.collect();
        Self { areas, last_rows }
    }
}

impl AreaIndex {
    pub(crate) fn all(&self) -> impl Iterator<Item = Area> + '_ {
        self.areas.iter().copied()
    }

    pub(crate) fn meeting(&self, area: Area) -> impl Iterator<Item = Area> + '_ {
        let end = self
            .areas
            .partition_point(|own| own.first().row.index() <= area.last().row.index());
        let start = self.last_rows[..end].partition_point(|&last| last < area.first().row.index());
        let near = self.areas[start..end].iter().copied();
        near.filter(move |own| own.intersects(area))
    }
}
