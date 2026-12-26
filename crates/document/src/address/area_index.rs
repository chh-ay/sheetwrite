//! Finds the areas that meet another one without going through all of them.

use sheetwrite_base::place::Area;

/// Areas of one sheet, by their first row.
#[derive(Debug, Default)]
pub(crate) struct AreaIndex {
    areas: Vec<Area>,
    /// The last row of all the areas up to this one.
    last_rows: Vec<u32>,
}

impl FromIterator<Area> for AreaIndex {
    fn from_iter<I: IntoIterator<Item = Area>>(areas: I) -> Self {
        let mut index = Self {
            areas: areas.into_iter().collect(),
            last_rows: Vec::new(),
        };
        let by_first_cell = |area: &Area| (area.first().row.index(), area.first().col.index());
        index.areas.sort_unstable_by_key(by_first_cell);

        let mut last = 0;
        index.last_rows.extend(index.areas.iter().map(|area| {
            last = last.max(area.last().row.index());
            last
        }));
        index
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
