use std::borrow::Cow;
use std::ops::Range;

use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u64};
use sheetwrite_base::{Area, Axis, Lines};

/// Neighbouring cells with one style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StyleRun {
    pub cell_count: u64,
    /// `None` leaves the cells alone, such as those that weren't loaded.
    pub style: Option<u32>,
}

/// The style of each cell of an area, down one column after the other. Real
/// columns have few runs, so this doesn't grow with the sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyleRuns {
    area: Area,
    runs: Vec<StyleRun>,
}

impl StyleRuns {
    /// `None` unless there is one style for each cell.
    pub fn new(area: Area, styles: impl IntoIterator<Item = Option<u32>>) -> Option<Self> {
        Self::from_counts(area, styles.into_iter().map(|style| (1, style)))
    }

    /// How many cells, one after the other, have a style. Neighbours with the same one become
    /// one run. `None` unless there is one style for each cell.
    pub fn from_counts(
        area: Area,
        counts: impl IntoIterator<Item = (u64, Option<u32>)>,
    ) -> Option<Self> {
        let mut runs: Vec<StyleRun> = Vec::new();
        let mut covered = 0;
        for (cell_count, style) in counts {
            covered += cell_count;
            match runs.last_mut() {
                Some(last) if last.style == style => last.cell_count += cell_count,
                _ => runs.push(StyleRun { cell_count, style }),
            }
        }

        (covered == cells_in(area)).then_some(Self { area, runs })
    }

    pub(crate) fn change_styles(&mut self, after: &mut dyn FnMut(u32) -> u32) {
        for style in self.runs.iter_mut().filter_map(|run| run.style.as_mut()) {
            *style = after(*style);
        }
    }

    #[must_use]
    pub fn uniform(area: Area, style: u32) -> Self {
        let run = StyleRun {
            cell_count: cells_in(area),
            style: Some(style),
        };
        Self {
            area,
            runs: vec![run],
        }
    }

    /// The styles of parts of the area, each where it is now. `None` unless each part keeps
    /// its size and is in the area.
    pub(crate) fn of_parts(&self, parts: &[(Area, Area)]) -> Option<Vec<Self>> {
        let by_place = StylesByPlace::new(self);
        let of_part =
            |&(before, after): &(Area, Area)| Self::from_counts(after, by_place.of_cells(before));
        parts.iter().map(of_part).collect()
    }

    /// The cells that get a style. One area when all of them do.
    pub(crate) fn styled_areas(&self) -> Vec<Area> {
        if self.runs.iter().all(|run| run.style.is_some()) {
            return vec![self.area];
        }

        let mut areas = Vec::new();
        let mut start = 0;
        for run in &self.runs {
            let end = start + run.cell_count;
            if run.style.is_some() {
                areas.extend(self.areas_of(start..end));
            }
            start = end;
        }
        areas
    }

    /// The cells that get a style, one area for each column.
    pub fn styled_columns(&self) -> impl Iterator<Item = (u32, Area)> + '_ {
        let mut end = 0;
        let runs = self.runs.iter().filter_map(move |run| {
            let start = end;
            end += run.cell_count;
            run.style.map(|style| (style, start..end))
        });
        runs.flat_map(|(style, cells)| self.areas_of(cells).map(move |area| (style, area)))
    }

    /// One area for each column.
    fn areas_of(&self, cells: Range<u64>) -> impl Iterator<Item = Area> + '_ {
        let [rows, columns] = [Axis::Row, Axis::Column].map(|axis| self.area.lines(axis));
        let row_count = u64::from(rows.count());
        let touched = cells.start.div_euclid(row_count)..cells.end.div_ceil(row_count);
        touched.map(move |index| {
            let top = index * row_count;
            let [first, end] = [cells.start.max(top), cells.end.min(top + row_count)]
                .map(|at| u32_from_usize(usize_from_u64(at - top)));
            let own_rows = Lines::new(Axis::Row, rows.first() + first, end - first);
            let column = columns.first() + u32_from_usize(usize_from_u64(index));
            let own_column = Lines::new(Axis::Column, column, 1);
            let part = own_rows
                .zip(own_column)
                .map(|(rows, column)| self.area.with_lines(rows).with_lines(column));
            // Locks are asked about these cells, so rather too many than too few.
            part.unwrap_or(self.area)
        })
    }

    pub(crate) fn changes_nothing(&self) -> bool {
        self.runs.iter().all(|run| run.style.is_none())
    }

    #[must_use]
    pub const fn area(&self) -> Area {
        self.area
    }

    #[must_use]
    pub fn runs(&self) -> &[StyleRun] {
        &self.runs
    }

    /// One for each cell.
    pub fn styles(&self) -> impl Iterator<Item = Option<u32>> + '_ {
        self.runs
            .iter()
            .flat_map(|run| (0..run.cell_count).map(|_| run.style))
    }
}

/// Runs that are asked for the styles of many parts.
pub(crate) struct StylesByPlace<'r> {
    styles: &'r StyleRuns,
    /// How many cells there are up to the end of each run.
    ends: Vec<u64>,
}

impl<'r> StylesByPlace<'r> {
    pub(crate) fn new(styles: &'r StyleRuns) -> Self {
        let mut end = 0;
        let ends = styles.runs.iter().map(|run| {
            end += run.cell_count;
            end
        });

        Self {
            styles,
            ends: ends.collect(),
        }
    }

    /// Down one column after the other, how many cells have a style. Cells outside have none,
    /// so that they are missing in the count.
    pub(crate) fn of_cells(&self, part: Area) -> impl Iterator<Item = (u64, Option<u32>)> + '_ {
        let inside = self.styles.area.covers(part).then_some(part);
        let columns = inside.into_iter().flat_map(|own| self.columns_of(own));
        columns.flat_map(|cells| self.in_range(cells))
    }

    /// `None` unless the part is inside.
    pub(crate) fn part(&self, part: Area) -> Option<Cow<'r, StyleRuns>> {
        if part == self.styles.area {
            return Some(Cow::Borrowed(self.styles));
        }
        StyleRuns::from_counts(part, self.of_cells(part)).map(Cow::Owned)
    }

    /// The cells of each column of the part, as the runs count them.
    fn columns_of(&self, part: Area) -> impl Iterator<Item = Range<u64>> + use<'r> {
        let whole = self.styles.area;
        let row_count = u64::from(whole.lines(Axis::Row).count());
        let first = whole.first();
        let above = u64::from(part.first().row.index() - first.row.index());
        let count = u64::from(part.lines(Axis::Row).count());

        let columns = part.first().col.index()..=part.last().col.index();
        columns.map(move |column| {
            let start = u64::from(column - first.col.index()) * row_count + above;
            start..start + count
        })
    }

    fn in_range(&self, cells: Range<u64>) -> impl Iterator<Item = (u64, Option<u32>)> + '_ {
        let first = self.ends.partition_point(|&end| end <= cells.start);
        let mut at = cells.start;
        let runs = self.styles.runs.iter().zip(&self.ends).skip(first);
        runs.map_while(move |(run, &end)| {
            let until = cells.end.min(end);
            let cell_count = until - at;
            at = until;
            (cell_count > 0).then_some((cell_count, run.style))
        })
    }
}

fn cells_in(area: Area) -> u64 {
    let (first, last) = (area.first(), area.last());
    let rows = u64::from(last.row.index() - first.row.index()) + 1;
    let columns = u64::from(last.col.index() - first.col.index()) + 1;

    rows * columns
}

#[cfg(test)]
mod tests;
