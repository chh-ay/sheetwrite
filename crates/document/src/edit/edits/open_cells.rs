use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::Lines;

/// The cells of the area outside all the closed places. Goes down the rows once,
/// because there can be a place for every second row. A part goes on for as long
/// as its columns are open, whatever happens beside it.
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

    let mut finished = Vec::new();
    let mut parts: Vec<Part> = Vec::new();
    let mut upcoming = places.into_iter().peekable();
    let mut here: Vec<Area> = Vec::new();

    for start in starts {
        here.retain(|place| place.lines(Axis::Row).last() >= start);
        while let Some(place) = upcoming.next_if(|place| place.lines(Axis::Row).first() <= start) {
            here.push(place);
        }

        let columns = open_columns(area.lines(Axis::Column), &mut here);
        parts = continued(parts, columns, start, area, &mut finished);
    }

    let end = rows.last() + 1;
    finished.extend(parts.iter().filter_map(|part| part.until(end, area)));
    finished.sort_unstable_by_key(|part| part.first());
    finished
}

/// Columns that have been open since a row.
struct Part {
    columns: Lines,
    first_row: u32,
}

impl Part {
    fn until(&self, end_row: u32, area: Area) -> Option<Area> {
        let rows = Lines::between(Axis::Row, self.first_row, end_row.checked_sub(1)?)?;
        Some(area.with_lines(rows).with_lines(self.columns))
    }
}

/// The parts for the rows from `start` on. Those whose columns aren't open alike
/// any more are finished. Both lists go from left to right.
fn continued(
    parts: Vec<Part>,
    columns: Vec<Lines>,
    start: u32,
    area: Area,
    finished: &mut Vec<Area>,
) -> Vec<Part> {
    let mut earlier = parts.into_iter().peekable();
    let mut next = Vec::with_capacity(columns.len());

    for open in columns {
        while let Some(part) = earlier.next_if(|part| part.columns.first() < open.first()) {
            finished.extend(part.until(start, area));
        }

        let same = earlier.next_if(|part| part.columns == open);
        next.push(same.unwrap_or(Part {
            columns: open,
            first_row: start,
        }));
    }

    finished.extend(earlier.filter_map(|part| part.until(start, area)));
    next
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
