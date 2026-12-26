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
        let ends: Vec<u64> = ends.collect();

        let row_count = u64::from(self.area.lines(Axis::Row).count());
        let first = self.area.first();
        let of_part = |&(before, after): &(Area, Area)| {
            let mut runs: Vec<StyleRun> = Vec::new();
            for column in before.first().col.index()..=before.last().col.index() {
                let above = u64::from(column.checked_sub(first.col.index())?) * row_count;
                let from = u64::from(before.first().row.index().checked_sub(first.row.index())?);
                let mut at = above + from;
                let last = at + u64::from(before.lines(Axis::Row).count());
                let mut run = ends.partition_point(|&end| end <= at);
                while at < last {
                    let style = self.runs.get(run)?.style;
                    let until = last.min(ends[run]);
                    match runs.last_mut() {
                        Some(own) if own.style == style => own.cell_count += until - at,
                        _ => runs.push(StyleRun {
                            cell_count: until - at,
                            style,
                        }),
                    }
                    at = until;
                    run += 1;
                }
            }
            Self::from_runs(after, runs)
        };
        parts.iter().map(of_part).collect()
    }

    /// The cells that get a style. One area when all of them do.
    pub(crate) fn styled_areas(&self) -> Vec<Area> {
        if self.runs.iter().all(|run| run.style.is_some()) {
            return vec![self.area];
        }

        let rows = self.area.lines(Axis::Row);
        let columns = self.area.lines(Axis::Column);
        let (mut column, mut row) = (columns.first(), rows.first());
        let mut areas = Vec::new();
        for run in &self.runs {
            let mut left = run.cell_count;
            while left > 0 {
                let to_end = rows.last() - row + 1;
                let count = u32::try_from(left).map_or(to_end, |count| count.min(to_end));
                if run.style.is_some() {
                    let own_rows = Lines::between(Axis::Row, row, row + count - 1);
                    let own_column = Lines::new(Axis::Column, column, 1);
                    let part = own_rows
                        .zip(own_column)
                        .map(|(rows, column)| self.area.with_lines(rows).with_lines(column));
                    areas.push(part.expect("a run lies in its area"));
                }
                left -= u64::from(count);
                row += count;
                if row > rows.last() {
                    row = rows.first();
                    column += 1;
                }
            }
        }
        areas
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
