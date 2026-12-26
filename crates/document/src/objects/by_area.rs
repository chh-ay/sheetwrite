//! Finds the objects on some cells without a look at those elsewhere, whether they
//! are many small ones or a few that cover whole columns.
//!
//! The areas are sorted by size and then by their first line. Areas of one size are
//! at most twice as long as each other, so the ones that reach a line start shortly
//! before it. A question makes one search for each size in use.

use std::cmp::Ordering;

use sheetwrite_base::{Area, Axis, Lines};

use super::sorted_blocks::SortedBlocks;
use crate::ids::ObjectId;
use crate::object::shared::SharedObject;
use crate::object::DocumentObject;
use crate::on_demand_object::OnDemandObject;
use crate::sorted_positions::sorted_positions;

type VisitId<'v> = dyn FnMut(&ObjectId) + 'v;
type VisitPlaced<'v> = dyn FnMut(&PlacedArea) + 'v;
type IsPlacedBefore<'f> = dyn Fn(&PlacedArea) -> bool + 'f;

#[derive(Clone, Debug, Default)]
pub(super) struct IdsByArea {
    /// In the order of size, first line and id. An object has one for each area.
    sorted: SortedBlocks<PlacedArea>,
}

#[derive(Clone, Debug)]
struct PlacedArea {
    size: AreaSize,
    first_line: u32,
    id: ObjectId,
    area: Area,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct AreaSize {
    /// Whole columns all start in the first row, so they are found by column.
    is_by_column: bool,
    /// The number of lines is at most 2 to the power of this, and more than half.
    exponent: u32,
}

impl AreaSize {
    const fn of(area: Area) -> Self {
        let rows = area.lines(Axis::Row).count();
        let is_by_column = rows == Axis::Row.length();
        let count = if is_by_column {
            area.lines(Axis::Column).count()
        } else {
            rows
        };

        Self {
            is_by_column,
            exponent: count.next_power_of_two().trailing_zeros(),
        }
    }

    const fn lines(self, area: Area) -> Lines {
        area.lines(if self.is_by_column {
            Axis::Column
        } else {
            Axis::Row
        })
    }

    /// No area of this size that starts before this line reaches `line`.
    const fn first_start(self, line: u32) -> u32 {
        line.saturating_sub((1 << self.exponent) - 1)
    }
}

impl PlacedArea {
    fn new(area: Area, id: &ObjectId) -> Self {
        let size = AreaSize::of(area);

        Self {
            size,
            first_line: size.lines(area).first(),
            id: id.clone(),
            area,
        }
    }

    fn compare(&self, other: &Self) -> Ordering {
        let place = |placed: &Self| (placed.size, placed.first_line);

        place(self)
            .cmp(&place(other))
            .then_with(|| self.id.cmp(&other.id))
    }
}

impl IdsByArea {
    pub(super) fn new(objects: &[SharedObject]) -> Self {
        let mut placed = Vec::new();
        for object in objects {
            for_each_area(object, &mut |area| {
                placed.push(PlacedArea::new(area, object.id()));
            });
        }

        Self::of_placed(&placed)
    }

    fn of_placed(placed: &[PlacedArea]) -> Self {
        let order = sorted_positions(placed.len(), &|one, other| match (
            placed.get(one),
            placed.get(other),
        ) {
            (Some(left), Some(right)) => left.compare(right),
            _ => Ordering::Equal,
        });
        let in_order = order
            .into_iter()
            .filter_map(|position| placed.get(position).cloned());

        Self {
            sorted: SortedBlocks::new(in_order),
        }
    }

    pub(super) fn insert(&mut self, object: &SharedObject) {
        for_each_area(object, &mut |area| {
            self.sorted
                .insert(PlacedArea::new(area, object.id()), PlacedArea::compare);
        });
    }

    pub(super) fn remove(&mut self, object: &SharedObject) {
        for_each_area(object, &mut |area| {
            let removed = PlacedArea::new(area, object.id());
            // Two areas of one object can start in the same row.
            self.sorted
                .remove(&|other| other.compare(&removed), &|other| {
                    other.area == area
                });
        });
    }

    /// Calls `visit` for each area on these cells. An object can come twice.
    pub(super) fn meeting(&self, cells: Area, visit: &mut VisitId<'_>) {
        self.near(cells, &mut |placed| {
            if placed.area.intersects(cells) {
                visit(&placed.id);
            }
        });
    }

    /// The areas that can be on these cells.
    fn near(&self, cells: Area, visit: &mut VisitPlaced<'_>) {
        let first_after = |is_before: &IsPlacedBefore<'_>| {
            self.sorted.from(is_before).next().map(|placed| placed.size)
        };

        let mut next_size = first_after(&|_| false);
        while let Some(size) = next_size {
            let asked = size.lines(cells);
            let nearest = (size, size.first_start(asked.first()));

            self.sorted
                .from(&|placed| (placed.size, placed.first_line) < nearest)
                .take_while(|placed| placed.size == size && placed.first_line <= asked.last())
                .for_each(&mut *visit);

            next_size = first_after(&|placed| placed.size <= size);
        }
    }
}

/// The cells of its sheet that the object is on. None for one that floats over them
/// or belongs to the workbook.
pub(crate) fn for_each_area(object: &DocumentObject, visit: &mut dyn FnMut(Area)) {
    match object {
        DocumentObject::Note(note) => visit(Area::new(note.cell, note.cell)),
        DocumentObject::SpillHolder(holder) => visit(Area::new(holder.cell, holder.cell)),
        DocumentObject::Merge(merge) => visit(merge.area.area()),
        DocumentObject::Link(link) => link.areas.as_slice().iter().copied().for_each(visit),
        DocumentObject::ProtectedRange(range) => {
            range.areas.as_slice().iter().copied().for_each(visit);
        }
        DocumentObject::Table(table) => visit(table.area),
        DocumentObject::DefinedName(_) => {}
        DocumentObject::OnDemand(on_demand) => {
            for_each_on_demand_area(on_demand.object(), visit);
        }
    }
}

fn for_each_on_demand_area(object: &OnDemandObject, visit: &mut dyn FnMut(Area)) {
    let areas = match object {
        OnDemandObject::ValidationRule(rule) => &rule.areas,
        OnDemandObject::ConditionalFormat(format) => &format.areas,
        OnDemandObject::SparklineGroup(group) => {
            for sparkline in group.sparklines.as_slice() {
                visit(Area::new(sparkline.cell, sparkline.cell));
            }
            return;
        }
        OnDemandObject::NamedView(_)
        | OnDemandObject::Picture(_)
        | OnDemandObject::KeptFrame(_)
        | OnDemandObject::Chart(_)
        | OnDemandObject::Slicer(_)
        | OnDemandObject::Timeline(_)
        | OnDemandObject::DashboardItem(_)
        | OnDemandObject::Relationship(_)
        | OnDemandObject::Measure(_)
        | OnDemandObject::CalculatedColumn(_)
        | OnDemandObject::DateTable(_)
        | OnDemandObject::Hierarchy(_)
        | OnDemandObject::StoredTable(_)
        | OnDemandObject::SavedQuery(_)
        | OnDemandObject::Pivot(_)
        | OnDemandObject::KeptPart(_) => return,
    };

    areas.as_slice().iter().copied().for_each(visit);
}

#[cfg(test)]
mod tests;
