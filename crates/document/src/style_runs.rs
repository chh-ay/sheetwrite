use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis};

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

    /// Leaves the cells of `places` alone.
    pub(crate) fn without(&self, places: &[Area]) -> Self {
        if places.is_empty() {
            return self.clone();
        }

        let mut styles: Vec<Option<u32>> = self.styles().collect();
        let (rows, columns) = (self.area.lines(Axis::Row), self.area.lines(Axis::Column));
        let row_count = usize_from_u32(rows.count());
        let left = places
            .iter()
            .filter_map(|place| place.intersection(self.area));
        for place in left {
            let own_rows = place.lines(Axis::Row);
            let start = usize_from_u32(own_rows.first() - rows.first());
            let own_columns = place.lines(Axis::Column);
            for column in own_columns.first()..=own_columns.last() {
                let top = usize_from_u32(column - columns.first()) * row_count + start;
                let cells = styles.iter_mut().skip(top);
                cells
                    .take(usize_from_u32(own_rows.count()))
                    .for_each(|style| *style = None);
            }
        }

        // As many styles as before.
        Self::new(self.area, styles).unwrap_or_else(|| self.clone())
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
