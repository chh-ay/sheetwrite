//! What a chart draws of a pivot. As in Excel's pivot chart, the row items are the points, and each
//! column item with each value is a series. Totals are no points.

use super::axis::ROOT;
use super::cache::PivotCache;
use super::group_pair::GroupPair;
use super::layout::lines::{Line, LineKind, ROOT_LEVEL};
use super::layout::{LayoutFor, PivotLayout};
use crate::types::{FormulaError, Value};

/// The same limits as `MAX_CHART_POINTS` and `MAX_CHART_SERIES` of a chart over cells.
const POINTS_MAX: usize = 10_000;
const SERIES_MAX: usize = 32;

#[derive(Clone, Debug, PartialEq)]
pub struct PivotChartData {
    pub points: Vec<PivotChartItem>,
    pub series: Vec<PivotSeries>,
    /// There are more points or series than a chart draws.
    pub is_cut: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PivotChartItem {
    /// As shown, outermost first. A collapsed item has fewer than the others.
    pub labels: Vec<Value>,
    /// The items themselves, which a rename doesn't change.
    pub items: Vec<Value>,
    /// The place of the value among the pivot's values, on the axis that has them.
    pub value: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PivotSeries {
    pub named_by: PivotChartItem,
    /// One for each point; `None` where the pivot shows no number.
    pub numbers: Vec<Option<f64>>,
}

impl PivotCache {
    /// `layout` is one for a chart. `plotted` tells which values the chart draws, by their place;
    /// `measure` gives a measure's value at an offset of the layout.
    pub(crate) fn chart_data(
        &self,
        layout: &PivotLayout,
        plotted: impl Fn(usize) -> bool,
        measure: impl Fn(usize) -> Option<f64>,
    ) -> PivotChartData {
        let rows = drawn_lines(layout, &layout.row_lines, &plotted);
        let columns = drawn_lines(layout, &layout.col_lines, &plotted);
        let is_cut = rows.len() > POINTS_MAX || columns.len() > SERIES_MAX;
        let points = &rows[..rows.len().min(POINTS_MAX)];

        // For Excel's pivot chart an error is a gap, whatever text the pivot shows for it. An empty
        // cell is one too, unless the pivot shows a number there.
        let empty_text = self.definition().options.empty_text.as_deref();
        let empty_number = empty_text.and_then(|text| text.trim().parse::<f64>().ok());
        let number_at = |(row, row_line): (usize, Line), (column, column_line): (usize, Line)| {
            let slots = row_line.slot().or_else(|| column_line.slot());
            let slot = slots.or_else(|| self.single_value_slot())?;
            let groups = GroupPair {
                row: row_line.group,
                column: column_line.group,
            };
            match self.calculated_value(layout, groups, slot) {
                Value::Number(number) => Some(number),
                Value::Blank => {
                    let offset =
                        (layout.header_rows + row) * layout.columns + layout.label_cols + column;
                    measure(offset).or(empty_number)
                }
                Value::Text(_) | Value::Bool(_) | Value::Error(_) => None,
            }
        };
        let series = columns.iter().take(SERIES_MAX).map(|&drawn| {
            let numbers = points.iter().map(|&point| number_at(point, drawn));
            PivotSeries {
                named_by: self.chart_item(layout, false, drawn.1),
                numbers: numbers.collect(),
            }
        });

        let items = points
            .iter()
            .map(|&(_, line)| self.chart_item(layout, true, line));
        PivotChartData {
            points: items.collect(),
            series: series.collect(),
            is_cut,
        }
    }

    /// Every item of the rows, without totals.
    pub(crate) fn row_items(&self) -> Result<Vec<PivotChartItem>, FormulaError> {
        let layout = self.layout(LayoutFor::Chart)?;
        let lines = drawn_lines(&layout, &layout.row_lines, |_| true).into_iter();
        Ok(lines
            .map(|(_, line)| self.chart_item(&layout, true, line))
            .collect())
    }

    /// Of all rows, for the value at `slot`.
    pub(crate) fn grand_value(&self, slot: usize) -> Value {
        let everything = GroupPair {
            row: ROOT,
            column: ROOT,
        };
        self.slot_value(slot, everything)
    }

    fn chart_item(&self, layout: &PivotLayout, on_rows: bool, line: Line) -> PivotChartItem {
        let levels = if on_rows {
            &layout.row_levels
        } else {
            &layout.col_levels
        };
        let shown = if line.level == ROOT_LEVEL {
            0
        } else {
            usize::from(line.level) + 1
        };

        let labels = levels[..shown].iter();
        let items = self.group_items(on_rows, line.group).into_iter();
        PivotChartItem {
            labels: labels
                .map(|&level| self.level_label(on_rows, line, level))
                .collect(),
            items: items.map(|(_, item)| item.clone()).collect(),
            value: line.slot(),
        }
    }
}

/// With each line's place on its axis.
fn drawn_lines(
    layout: &PivotLayout,
    lines: &[Line],
    plotted: impl Fn(usize) -> bool,
) -> Vec<(usize, Line)> {
    if layout.placeholder {
        return Vec::new();
    }
    let placed = lines.iter().copied().enumerate();
    placed
        .filter(|(_, line)| line.kind == LineKind::Item && line.slot().is_none_or(&plotted))
        .collect()
}
