use sheetwrite_base::Area;

use crate::object::shared::SharedObject;
use crate::object::DocumentObject;
use crate::sorted_positions::sorted_positions;

/// The cells that no other object of the same type may lie on. `None` for a type
/// whose objects may overlap or are on no cells.
pub(crate) const fn exclusive_area(object: &DocumentObject) -> Option<Area> {
    match object {
        DocumentObject::Note(note) => Some(Area::new(note.cell, note.cell)),
        DocumentObject::Merge(merge) => Some(merge.area.area()),
        DocumentObject::Link(_)
        | DocumentObject::ProtectedRange(_)
        | DocumentObject::NamedView(_)
        | DocumentObject::Picture(_)
        | DocumentObject::SparklineGroup(_)
        | DocumentObject::Chart(_)
        | DocumentObject::Slicer(_)
        | DocumentObject::Timeline(_)
        | DocumentObject::DashboardItem(_)
        | DocumentObject::Pivot(_)
        | DocumentObject::Relationship(_)
        | DocumentObject::Measure(_)
        | DocumentObject::CalculatedColumn(_)
        | DocumentObject::DateTable(_)
        | DocumentObject::Hierarchy(_)
        | DocumentObject::StoredTable(_)
        | DocumentObject::SavedQuery(_) => None,
    }
}

/// Finds the objects near some rows without a look at all the others.
#[derive(Clone, Debug)]
pub(super) struct ObjectsByRow {
    /// In the order of their first cells, down the rows.
    placed: Vec<(Area, SharedObject)>,
    /// No object has more rows.
    row_count_max: u32,
}

impl ObjectsByRow {
    /// `None` for objects without an area of their own.
    pub(super) fn new(objects: &[SharedObject]) -> Option<Self> {
        let areas: Vec<Area> = objects
            .iter()
            .map(|object| exclusive_area(object))
            .collect::<Option<_>>()?;
        let first_cell = |position: usize| areas.get(position).map(|area| area.first());
        let order = sorted_positions(areas.len(), &|one, other| {
            first_cell(one).cmp(&first_cell(other))
        });

        let mut placed = Vec::with_capacity(objects.len());
        let mut row_count_max = 0;
        for position in order {
            row_count_max = row_count_max.max(row_count(areas[position]));
            placed.push((areas[position], objects[position].clone()));
        }

        Some(Self {
            placed,
            row_count_max,
        })
    }

    pub(super) fn insert(&mut self, object: &SharedObject) {
        let Some(area) = exclusive_area(object) else {
            return;
        };

        self.row_count_max = self.row_count_max.max(row_count(area));
        let place = self.place_of_first_cell(area);
        self.placed.insert(place, (area, object.clone()));
    }

    pub(super) fn remove(&mut self, object: &SharedObject) {
        let Some(area) = exclusive_area(object) else {
            return;
        };

        // While a change is made, two objects can start at the same cell.
        let place = self.place_of_first_cell(area);
        let same_id = |(_, other): &(Area, SharedObject)| other == object;
        if let Some(offset) = self.placed[place..].iter().position(same_id) {
            self.placed.remove(place + offset);
        }
    }

    pub(super) fn on_rows(&self, [first, last]: [u32; 2]) -> Vec<&SharedObject> {
        let nearest = first.saturating_sub(self.row_count_max);
        let start = self
            .placed
            .partition_point(|(area, _)| first_row(*area) < nearest);

        self.placed[start..]
            .iter()
            .take_while(|(area, _)| first_row(*area) <= last)
            .filter(|(area, _)| area.last().row.index() >= first)
            .map(|(_, object)| object)
            .collect()
    }

    fn place_of_first_cell(&self, area: Area) -> usize {
        self.placed
            .partition_point(|(other, _)| other.first() < area.first())
    }
}

/// [`ObjectsByRow::on_rows`] for a list that isn't sorted by row.
pub(super) fn on_rows(objects: &[SharedObject], [first, last]: [u32; 2]) -> Vec<&SharedObject> {
    objects
        .iter()
        .filter(|object| {
            exclusive_area(object)
                .is_some_and(|area| first_row(area) <= last && area.last().row.index() >= first)
        })
        .collect()
}

const fn first_row(area: Area) -> u32 {
    area.first().row.index()
}

const fn row_count(area: Area) -> u32 {
    area.last().row.index() - area.first().row.index() + 1
}
