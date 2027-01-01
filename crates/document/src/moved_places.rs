//! Where the places that a grid keeps are after an edit: what is selected, where somebody
//! types, and what was copied.

use sheetwrite_base::{Area, Axis, Cut, CutAway, Shift};

use crate::address::A1Reference;
use crate::change::row_sort::RowSort;
use crate::change::{on_sheet, MoveChange};
use crate::ids::SheetId;
use crate::record::{read_with, write_list_with, Input, OnDemandCode, Record, RecordError};
use crate::sheet_area::SheetArea;
use crate::sorted_rows::RowOrder;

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
/// `None` when nothing has moved. The places aren't read then, because a copied list with a
/// filter can have thousands of areas, and every typed value would read them. So a mistake in
/// them shows only once the edit is made, and the edit stays.
#[must_use]
pub fn places_after<'s>(
    places: &str,
    moves: &[MoveChange],
    sheet_id_of: impl Fn(&str) -> Option<&'s SheetId>,
    sheet_name_of: impl Fn(&SheetId) -> Option<&'s str>,
) -> Option<Result<String, RecordError>> {
    if moves.is_empty() {
        return None;
    }

    let before = match read_places(places) {
        Ok(read) => read,
        Err(error) => return Some(Err(error)),
    };
    let followers: Vec<_> = moves.iter().map(Follower::of).collect();
    let after = before.iter().map(|addresses| {
        let areas = addresses.iter().filter_map(|address| {
            let sheet_id = sheet_id_of(address.sheet_name()?)?;
            let areas = address.areas().iter();
            Some(areas.map(|&area| on_sheet(sheet_id, area)))
        });
        place_after(areas.flatten().collect(), &followers)
    });

    let write_area = |cells: SheetArea, out: &mut String| {
        A1Reference::new(sheet_name_of(&cells.sheet_id), cells.area).write(out);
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
    let mut after = areas;
    for follower in followers {
        after = after
            .into_iter()
            .flat_map(|cells| follower.follow(cells))
            .collect();
        if after.len() > count_max {
            return None;
        }
    }
    Some(after)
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

    fn follow(&self, cells: SheetArea) -> Vec<SheetArea> {
        let SheetArea { sheet_id, area } = &cells;
        let on_own_sheet = |areas: Vec<Area>| {
            let places = areas.into_iter().map(|own| on_sheet(sheet_id, own));
            places.collect()
        };

        match self {
            Self::Shift(sheet, shift) if *sheet == sheet_id => {
                on_own_sheet(after_shift(*shift, *area))
            }
            Self::Cut {
                source,
                target,
                cut,
            } if *source == sheet_id => vec![match cut.cut_away(*area) {
                CutAway::Taken(moved) => on_sheet(target, moved),
                CutAway::Left(left) => on_sheet(sheet_id, left),
            }],
            Self::Sort { sort, new_rows } if sort.sheet_id() == sheet_id => {
                on_own_sheet(after_sort(sort, new_rows, *area))
            }
            Self::Shift(..) | Self::Cut { .. } | Self::Sort { .. } => vec![cells],
        }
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
fn after_sort(sort: &RowSort, new_rows: &RowOrder, area: Area) -> Vec<Area> {
    let sorted = sort.areas();
    let is_whole_rows = |own: Area| own.lines(Axis::Column).is_whole_sheet();
    let holds_all = area.lines(Axis::Row).covers(sort.rows());
    if holds_all || (is_whole_rows(area) && !sorted.iter().any(|&own| is_whole_rows(own))) {
        return vec![area];
    }

    let moved = sorted.iter().filter_map(|own| own.intersection(area));
    let mut after: Vec<_> = moved
        .flat_map(|own| sort.pieces_after(own, new_rows))
        .collect();
    after.extend(area.without_all(&sorted));
    after
}

#[cfg(test)]
mod tests;
