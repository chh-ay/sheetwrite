use rustc_hash::FxHashMap;
use sheetwrite_base::{Area, Axis};

use crate::block_area::cells_of;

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

    /// The cells that get a style. Neighbouring columns are one area where they get it in
    /// the same rows.
    pub(crate) fn written_areas(&self) -> Vec<Area> {
        if self.runs.iter().all(|run| run.style.is_some()) {
            return vec![self.area];
        }

        let mut down_columns: Vec<Area> = Vec::new();
        for (cell, style) in cells_of(self.area).zip(self.styles()) {
            if style.is_none() {
                continue;
            }
            let above = down_columns.last_mut().filter(|area| {
                let end = area.last();
                end.col == cell.col && end.row.index() + 1 == cell.row.index()
            });
            match above {
                Some(area) => *area = Area::new(area.first(), cell),
                None => down_columns.push(Area::new(cell, cell)),
            }
        }

        let mut areas: Vec<Area> = Vec::new();
        let mut last_with_rows = FxHashMap::default();
        for part in down_columns {
            let rows = (part.first().row.index(), part.last().row.index());
            let alike = last_with_rows.get(&rows).and_then(|&at| areas.get_mut(at));
            let on_the_left = alike.filter(|area: &&mut Area| {
                area.lines(Axis::Column).last() + 1 == part.lines(Axis::Column).first()
            });
            if let Some(area) = on_the_left {
                *area = Area::new(area.first(), part.last());
            } else {
                last_with_rows.insert(rows, areas.len());
                areas.push(part);
            }
        }

        areas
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
