//! Where the places that a grid keeps are after an edit: what is selected, where somebody
//! types, and what was copied.

use sheetwrite_base::{Area, Axis, Cut, CutAway, Shift};

use crate::address::A1Reference;
use crate::change::row_sort::RowSort;
use crate::change::{on_sheet, MoveChange};
use crate::ids::SheetId;
use crate::record::{read_with, write_list_with, Input, OnDemandCode, Record, RecordError};
use crate::sheet_area::SheetArea;
use crate::sheet_name::SheetName;
use crate::sorted_rows::RowOrder;
use crate::tabs::Tabs;

/// A sort can scatter a selection over as many areas as it has rows. A place that gets more new
/// areas than this is given up. It must not come back larger instead: Delete would then clear
/// cells that nobody chose.
const ADDED_AREAS_MAX: usize = 1_000;

/// `places` is a JSON list, and each place in it a list of addresses with their sheets. The
/// answer is the same list with the addresses after these moves: none for a place that was
/// deleted, and `null` for one that was scattered. Areas are never joined.
///
/// A place is where somebody looks, so it stays when cells are pasted onto it, unlike a
/// reference in a formula. It never takes in other cells than those that are inserted into it.
///
/// The addresses name their sheets as `tabs_before` does, and the answer as `tabs_now` does. A
/// place on a sheet that is gone counts as deleted.
///
/// `None` when nothing has moved and no tab has changed. The places aren't read then, because a
/// copied list with a filter can have thousands of areas, and every typed value would read
/// them. So a mistake in them shows only once the edit is made, and the edit stays.
#[must_use]
pub fn places_after(
    places: &str,
    moves: &[MoveChange],
    tabs_before: &Tabs,
    tabs_now: &Tabs,
) -> Option<Result<String, RecordError>> {
    if moves.is_empty() && tabs_before == tabs_now {
        return None;
    }

    let before = match read_places(places) {
        Ok(read) => read,
        Err(error) => return Some(Err(error)),
    };
    let followers: Vec<_> = moves.iter().map(Follower::of).collect();
    let after = before.iter().map(|addresses| {
        let areas = addresses.iter().filter_map(|address| {
            let name = SheetName::kept(address.sheet_name()?);
            let sheet_id = tabs_before.sheet_id_of_name_key(name.key())?;
            let areas = address.areas().iter();
            Some(areas.map(|&area| on_sheet(sheet_id, area)))
        });
        let mut after = place_after(areas.flatten().collect(), &followers)?;
        after.retain(|cells| tabs_now.tab(&cells.sheet_id).is_some());
        Some(after)
    });

    let write_area = |cells: SheetArea, out: &mut String| {
        let name = tabs_now.tab(&cells.sheet_id).map(|tab| tab.name.as_str());
        A1Reference::new(name, cells.area).write(out);
    };
    let mut json = String::new();
    write_list_with(&mut json, after, |place, out| match place {
        Some(areas) => write_list_with(out, areas, write_area),
        None => out.push_str("null"),
    });
    Some(Ok(json))
}

fn read_places(places: &str) -> Result<Vec<Vec<A1Reference>>, RecordError> {
    read_with(places, OnDemandCode::Loaded, |input| {
        let mut all = Vec::new();
        input.each_entry(usize::MAX, |place| {
            let mut addresses = Vec::new();
            place.each_entry(usize::MAX, |entry| addresses.push(read_address(entry)));
            all.push(addresses);
        });
        all
    })
}

/// Refuses an address without its sheet.
fn read_address(input: &mut Input<'_, '_>) -> A1Reference {
    let address = <A1Reference as Record>::read(input);
    if address.sheet_name().is_none() {
        input.refuse();
    }
    address
}

/// `None` when the place was scattered.
fn place_after(areas: Vec<SheetArea>, followers: &[Follower<'_>]) -> Option<Vec<SheetArea>> {
    let count_max = areas.len() + ADDED_AREAS_MAX;
    let mut places = areas;
    for follower in followers {
        let mut after = Vec::with_capacity(places.len());
        for cells in places {
            follower.follow(cells, count_max, &mut after)?;
        }
        if after.len() > count_max {
            return None;
        }
        places = after;
    }
    Some(places)
}

enum Follower<'m> {
    Shift(&'m SheetId, Shift),
    Cut {
        source: &'m SheetId,
        target: &'m SheetId,
        cut: Cut,
    },
    Sort {
        sort: &'m RowSort,
        new_rows: RowOrder,
    },
}

impl<'m> Follower<'m> {
    fn of(moved: &'m MoveChange) -> Self {
        match moved {
            MoveChange::Shift {
                sheet,
                shift: Shift::Cut(cut),
            } => Self::Cut {
                source: sheet,
                target: sheet,
                cut: *cut,
            },
            MoveChange::Shift { sheet, shift } => Self::Shift(sheet, *shift),
            MoveChange::CutToSheet {
                source,
                target,
                cut,
            } => Self::Cut {
                source,
                target,
                cut: *cut,
            },
            MoveChange::Permute(sort) => Self::Sort {
                sort,
                new_rows: sort.order().reversed(),
            },
        }
    }

    /// `None` when a sort scatters them over more than `count_max` areas.
    fn follow(&self, cells: SheetArea, count_max: usize, after: &mut Vec<SheetArea>) -> Option<()> {
        let SheetArea { sheet_id, area } = &cells;
        match self {
            Self::Shift(sheet, shift) if *sheet == sheet_id => {
                let places = after_shift(*shift, *area).into_iter();
                after.extend(places.map(|own| on_sheet(sheet_id, own)));
            }
            Self::Cut {
                source,
                target,
                cut,
            } if *source == sheet_id => after.push(match cut.cut_away(*area) {
                CutAway::Taken(moved) => on_sheet(target, moved),
                CutAway::Left(left) => on_sheet(sheet_id, left),
            }),
            Self::Sort { sort, new_rows }
                if sort.sheet_id() == sheet_id && !stays_in_sort(sort, *area) =>
            {
                let sorted = sort.areas();
                for own in sorted.iter().filter_map(|own| own.intersection(*area)) {
                    let pieces_max = count_max.saturating_sub(after.len());
                    let places = sort.pieces_after(own, new_rows, pieces_max)?;
                    after.extend(places.into_iter().map(|own| on_sheet(sheet_id, own)));
                }
                let beside = area.without_all(&sorted).into_iter();
                after.extend(beside.map(|own| on_sheet(sheet_id, own)));
            }
            Self::Shift(..) | Self::Cut { .. } | Self::Sort { .. } => after.push(cells),
        }
        Some(())
    }
}

/// Moved lines take a place along line by line, as a sort does. A place that is pushed only in a
/// part of its width stays.
fn after_shift(shift: Shift, area: Area) -> Vec<Area> {
    match shift {
        Shift::Part(part) if part.across().covers(area.lines(part.across().axis())) => {
            Shift::Lines(part.shift()).pieces(area)
        }
        Shift::Part(_) => vec![area],
        Shift::Lines(_) | Shift::Cut(_) => shift.pieces(area),
    }
}

/// Each row goes with its record. Whole rows only do so when whole rows were sorted.
fn stays_in_sort(sort: &RowSort, area: Area) -> bool {
    let is_whole_rows = area.lines(Axis::Column).is_whole_sheet();
    let sorts_whole_rows = || {
        sort.columns()
            .iter()
            .any(|columns| columns.is_whole_sheet())
    };
    area.lines(Axis::Row).covers(sort.rows()) || (is_whole_rows && !sorts_whole_rows())
}

#[cfg(test)]
mod tests;
