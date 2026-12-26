use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::Area;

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

    /// Gives each style `n` the number `numbers[n]`.
    pub(crate) fn renumber(&mut self, numbers: &[u32]) {
        for style in self.runs.iter_mut().filter_map(|run| run.style.as_mut()) {
            *style = numbers[usize_from_u32(*style)];
        }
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
