use sheetwrite_base::{Area, Axis, Lines};

/// The cells of the area outside all the closed places, as few areas as going
/// down the rows gives. One pass, because there can be a place for every second
/// row.
pub(super) fn open_cells(area: Area, closed: &[Area]) -> Vec<Area> {
    let mut places: Vec<Area> = closed
        .iter()
        .filter_map(|place| place.intersection(area))
        .collect();
    places.sort_unstable_by_key(|place| place.first());

    let rows = area.lines(Axis::Row);
    let mut starts: Vec<u32> = places
        .iter()
        .map(|place| place.lines(Axis::Row))
        .flat_map(|lines| [lines.first(), lines.last() + 1])
        .chain([rows.first()])
        .filter(|&row| row <= rows.last())
        .collect();
    starts.sort_unstable();
    starts.dedup();

    let mut open = Vec::new();
    let mut band = Band {
        first_row: rows.first(),
        columns: Vec::new(),
    };
    let mut upcoming = places.into_iter().peekable();
    let mut here: Vec<Area> = Vec::new();

    for start in starts {
        here.retain(|place| place.lines(Axis::Row).last() >= start);
        while let Some(place) = upcoming.next_if(|place| place.lines(Axis::Row).first() <= start) {
            here.push(place);
        }

        let columns = open_columns(area.lines(Axis::Column), &mut here);
        if columns != band.columns {
            band.close(area, start, &mut open);
            band = Band {
                first_row: start,
                columns,
            };
        }
    }

    band.close(area, rows.last() + 1, &mut open);
    open
}

/// Rows that are open in the same columns.
struct Band {
    first_row: u32,
    columns: Vec<Lines>,
}

impl Band {
    fn close(&self, area: Area, end_row: u32, open: &mut Vec<Area>) {
        let rows = end_row
            .checked_sub(1)
            .and_then(|last| Lines::between(Axis::Row, self.first_row, last));

        if let Some(lines_down) = rows {
            let across = area.with_lines(lines_down);
            open.extend(self.columns.iter().map(|lines| across.with_lines(*lines)));
        }
    }
}

fn open_columns(all: Lines, closed: &mut [Area]) -> Vec<Lines> {
    closed.sort_unstable_by_key(|place| place.first().col);

    let mut open = Vec::new();
    let mut next = all.first();
    for place in closed {
        let taken = place.lines(Axis::Column);
        if next < taken.first() {
            open.extend(Lines::between(Axis::Column, next, taken.first() - 1));
        }
        next = next.max(taken.last() + 1);
    }

    if next <= all.last() {
        open.extend(Lines::between(Axis::Column, next, all.last()));
    }
    open
}

#[cfg(test)]
mod tests;
