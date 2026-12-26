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
        let mut runs: Vec<StyleRun> = Vec::new();
        for style in styles {
            match runs.last_mut() {
                Some(last) if last.style == style => last.cell_count += 1,
                _ => runs.push(StyleRun {
                    cell_count: 1,
                    style,
                }),
            }
        }

        Self::from_runs(area, runs)
    }

    /// `None` unless the runs have one style for each cell.
    pub(crate) fn from_runs(area: Area, runs: Vec<StyleRun>) -> Option<Self> {
        let cell_count: u64 = runs.iter().map(|run| run.cell_count).sum();
        (cell_count == cells_in(area)).then_some(Self { area, runs })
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
        let mut end = 0;
        let ends = self.runs.iter().map(|run| {
            end += run.cell_count;
            end
        });
        let ends_of_runs: Vec<u64> = ends.collect();

        let of_part = |&(before, after): &(Area, Area)| {
            if !self.area.covers(before) {
                return None;
            }
            let mut runs = Vec::new();
            for cells in self.columns_of(before) {
                self.add_runs(&ends_of_runs, cells, &mut runs);
            }
            Self::from_runs(after, runs)
        };
        parts.iter().map(of_part).collect()
    }

    /// The cells of each column of the part, as the runs count them.
    fn columns_of(&self, part: Area) -> impl Iterator<Item = Range<u64>> {
        let row_count = u64::from(self.area.lines(Axis::Row).count());
        let first = self.area.first();
        let above = u64::from(part.first().row.index() - first.row.index());
        let count = u64::from(part.lines(Axis::Row).count());

        let columns = part.first().col.index()..=part.last().col.index();
        columns.map(move |column| {
            let start = u64::from(column - first.col.index()) * row_count + above;
            start..start + count
        })
    }

    fn add_runs(&self, ends: &[u64], cells: Range<u64>, runs: &mut Vec<StyleRun>) {
        let first = ends.partition_point(|&end| end <= cells.start);
        let mut at = cells.start;
        for (run, &end) in self.runs.iter().zip(ends).skip(first) {
            if at == cells.end {
                break;
            }
            let until = cells.end.min(end);
            match runs.last_mut() {
                Some(own) if own.style == run.style => own.cell_count += until - at,
                _ => runs.push(StyleRun {
                    cell_count: until - at,
                    style: run.style,
                }),
            }
            at = until;
        }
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

fn cells_in(area: Area) -> u64 {
    let (first, last) = (area.first(), area.last());
    let rows = u64::from(last.row.index() - first.row.index()) + 1;
    let columns = u64::from(last.col.index() - first.col.index()) + 1;

    rows * columns
}
