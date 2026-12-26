//! What the grid asks about a pivot: its status, its fields, its whole output, and what one of its
//! cells is.

use super::source::OpenSource;
use super::SourceRef;
use crate::convert::u32_from_usize;
use crate::eval::settled_cell_value;
use crate::pivot::grouping::DatePart;
use crate::pivot::{
    source_fields, CellArea, CellPath, GroupPair, LineKind, PivotCache, PivotLayout,
};
use crate::sheet_handle::SheetHandle;
use crate::store::measures::{pivot_measure_cells, MeasureValue};
use crate::store::CellStore;
use crate::types::{CellKey, FormulaError, Value, KIND_EMPTY};

/// Twin of `PIVOT_STATUS_STRIDE` in `packages/core/src/store/pivot-status.ts`.
pub(in crate::store) const STATUS_STRIDE: usize = 9;

/// `pivotQuery`'s questions: what a cell is, Show Details' rows, +/- buttons.
const QUERY_CELL_PATH: u32 = 0;
const QUERY_DETAIL_ROWS: u32 = 1;
const QUERY_EXPAND_BUTTONS: u32 = 2;
/// `at[0]` is its position among the calculated columns; the sheet and the pivot index are not
/// read.
const QUERY_CALCULATED_COLUMN: u32 = 3;
/// `at[0]` is the source field of a model pivot and `at[1]` the most items: those that a filter on
/// the field lists.
const QUERY_FIELD_ITEMS: u32 = 4;
/// `at[0]` is 1 for the rows and 0 for the columns.
const QUERY_AXIS_LINES: u32 = 5;

#[derive(Debug)]
pub struct PivotFields {
    names: Vec<String>,
    types: Vec<u8>,
    date_groups: Vec<u8>,
}

impl PivotFields {
    pub fn take_names(&mut self) -> Vec<String> {
        std::mem::take(&mut self.names)
    }

    pub fn take_types(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.types)
    }

    pub fn take_date_groups(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.date_groups)
    }
}

impl CellStore {
    pub fn pivot_status(&self, sheet: u32) -> Vec<u32> {
        // Only the pivot family fills the registry, so an empty one answers
        // without it.
        if self.pivots.is_none() {
            return Vec::new();
        }
        self.pivot_status_family(SheetHandle::from_raw(sheet))
    }

    pub fn pivot_extents(&self, sheet: u32) -> Vec<u32> {
        let Some(pivots) = self
            .pivots
            .as_deref()
            .and_then(|registry| registry.sheets.get(&SheetHandle::from_raw(sheet)))
        else {
            return Vec::new();
        };
        pivots
            .iter()
            .flat_map(|pivot| match pivot.attempt {
                Some(range) => [range.row_end + 1, range.col_end + 1],
                None => [0, 0],
            })
            .collect()
    }

    pub fn pivot_fields(&self, sheet: u32, index: usize) -> PivotFields {
        if self.pivots.is_none() {
            return PivotFields {
                names: Vec::new(),
                types: Vec::new(),
                date_groups: Vec::new(),
            };
        }
        self.pivot_fields_family(SheetHandle::from_raw(sheet), index)
    }

    pub fn pivot_output(&self, sheet: u32, index: usize) -> PivotOutput {
        if self.pivots.is_none() {
            return PivotOutput::default();
        }
        self.pivot_output_family(SheetHandle::from_raw(sheet), index)
    }

    pub fn pivot_row_depths(&self, sheet: u32, index: usize, start: usize, end: usize) -> Vec<u32> {
        if self.pivots.is_none() {
            return Vec::new();
        }
        self.pivot_row_depths_family(SheetHandle::from_raw(sheet), index, start, end)
    }

    pub fn pivot_query(&self, sheet: u32, index: usize, query: u32, at: &[u32]) -> PivotOutput {
        let handle = SheetHandle::from_raw(sheet);
        let (Some(&first), Some(&second)) = (at.first(), at.get(1)) else {
            return PivotOutput::default();
        };
        if self.pivots.is_none() && query != QUERY_CALCULATED_COLUMN {
            return PivotOutput::default();
        }
        self.pivot_query_family(handle, index, query, first as usize, second as usize)
    }

    #[inline(never)]
    fn pivot_status_family(&self, sheet: SheetHandle) -> Vec<u32> {
        let Some(pivots) = self
            .pivots
            .as_deref()
            .and_then(|registry| registry.sheets.get(&sheet))
        else {
            return Vec::new();
        };

        let data = &self.sheets[sheet];
        let mut status = Vec::with_capacity(pivots.len() * STATUS_STRIDE);
        for pivot in pivots {
            let (row, column) = pivot.saved.anchor;
            let record: [u32; STATUS_STRIDE] = match (pivot.error(), &pivot.layout) {
                (Some(error), _) => {
                    let user_anchor = data.formulas.contains((row, column))
                        || (data.cells.contains_cell(row as usize, column as usize)
                            && data
                                .cells
                                .source_kind_at(data.cells.index(row as usize, column as usize))
                                != KIND_EMPTY);
                    let size = u32::from(!user_anchor);
                    [error.slot() as u32 + 1, row, column, size, size, 0, 0, 0, 0]
                }
                (None, Some(layout)) => [
                    0,
                    row,
                    column,
                    layout.rows as u32,
                    layout.columns as u32,
                    layout.header_rows as u32,
                    layout.label_cols as u32,
                    layout.page_rows as u32,
                    layout.report_columns() as u32,
                ],
                (None, None) => [0, row, column, 0, 0, 0, 0, 0, 0],
            };
            status.extend(record);
        }

        status
    }

    #[inline(never)]
    fn pivot_fields_family(&self, sheet: SheetHandle, index: usize) -> PivotFields {
        let fields = self
            .pivots
            .as_deref()
            .and_then(|registry| registry.sheets.get(&sheet)?.get(index))
            .and_then(|pivot| {
                let rows = self.model_rows();
                OpenSource::open(&pivot.calculation.built_from, rows).ok()
            })
            .map(|source| source_fields(&source));

        fields.map_or_else(
            || PivotFields {
                names: Vec::new(),
                types: Vec::new(),
                date_groups: Vec::new(),
            },
            |found| {
                let bits_of =
                    |parts: &[DatePart]| parts.iter().fold(0, |bits, part| bits | 1 << part.code());
                PivotFields {
                    names: found.iter().map(|field| field.name.clone()).collect(),
                    types: found.iter().map(|field| field.kind as u8).collect(),
                    date_groups: found
                        .iter()
                        .map(|field| bits_of(field.date_parts))
                        .collect(),
                }
            },
        )
    }

    #[inline(never)]
    pub(super) fn pivot_output_family(&self, sheet: SheetHandle, index: usize) -> PivotOutput {
        let mut output = PivotOutput::default();
        let Some(pivot) = self
            .pivots
            .as_deref()
            .and_then(|registry| registry.sheets.get(&sheet)?.get(index))
        else {
            return output;
        };

        let Some((cache, layout)) = self.answers_of(pivot) else {
            return output;
        };

        output.layout = [
            layout.rows,
            layout.columns,
            layout.header_rows,
            layout.label_cols,
            layout.page_rows,
            layout.report_columns(),
        ]
        .map(u32_from_usize);
        let mut cells: Vec<Value> = (0..layout.rows * layout.columns)
            .map(|offset| cache.cell(layout, offset))
            .collect();

        // Measure slots are blank in the cache; their values are computed
        // here, as `update_pivot` computes them for placed output.
        let measures = match &pivot.calculation.built_from.plan.source {
            SourceRef::Model { table, fields } => {
                pivot_measure_cells(self.model_rows(), cache, layout, table, fields)
            }
            SourceRef::Range { .. } | SourceRef::Table(_) | SourceRef::Invalid => Vec::new(),
        };

        for MeasureValue { offset, value, .. } in measures {
            cells[offset] = value;
        }

        for cell in &cells {
            output.push(cell);
        }

        output
    }

    #[inline(never)]
    pub(super) fn pivot_row_depths_family(
        &self,
        sheet: SheetHandle,
        index: usize,
        start: usize,
        end: usize,
    ) -> Vec<u32> {
        let Some(pivot) = self
            .pivots
            .as_deref()
            .and_then(|registry| registry.sheets.get(&sheet)?.get(index))
        else {
            return Vec::new();
        };
        let Some((cache, layout)) = self.answers_of(pivot) else {
            return Vec::new();
        };
        (start..end)
            .map_while(|row| cache.row_depth(layout, row))
            .collect()
    }

    #[inline(never)]
    #[expect(
        clippy::too_many_arguments,
        reason = "each question becomes a function of its own when pivots are in the document"
    )]
    fn pivot_query_family(
        &self,
        sheet: SheetHandle,
        index: usize,
        query: u32,
        first: usize,
        second: usize,
    ) -> PivotOutput {
        if query == QUERY_CELL_PATH {
            return self.pivot_cell_path(sheet, index, first, second);
        }

        if query == QUERY_CALCULATED_COLUMN {
            return self.calculated_column_output(first);
        }

        if query == QUERY_FIELD_ITEMS {
            return self.pivot_field_items(sheet, index, first, second);
        }

        if query == QUERY_AXIS_LINES {
            return self.pivot_axis_lines(sheet, index, first != 0);
        }

        let words = if query == QUERY_DETAIL_ROWS {
            self.pivot_detail_rows(sheet, index, first, second)
        } else if query == QUERY_EXPAND_BUTTONS {
            self.pivot_expand_buttons(sheet, index, first, second)
        } else {
            Vec::new()
        };

        let mut output = PivotOutput::default();
        for word in words {
            output.push(&Value::Number(f64::from(word)));
        }

        output
    }

    /// Describes the cell, counted from the anchor, as cells. First the info words: area, slot + 1,
    /// field axis (0 none, 1 rows, 2 columns), field depth, page field + 1, row item count and
    /// column item count, then each row item's field and each column item's field, outermost first.
    /// The items' keys follow in the same order. Areas: 0 outside, 1 report filter, 2 row caption,
    /// 3 column caption, 4 value caption, 5 row label, 6 column label, 7 value, 8 blank.
    pub(crate) fn pivot_cell_path(
        &self,
        sheet: SheetHandle,
        index: usize,
        row: usize,
        column: usize,
    ) -> PivotOutput {
        let mut output = PivotOutput::default();
        if let Some((cache, layout)) = self.pivot_cache_layout(sheet, index) {
            output.push_cell_path(cache, &cache.cell_path(layout, row, column));
        }
        output
    }

    /// Lists the lines in output order, as cells. Each line is its kind (0 item, 1 total, 2 blank),
    /// its slot + 1 (0 without Σ Values on the axis), its item count and the items' keys, outermost
    /// first.
    fn pivot_axis_lines(&self, sheet: SheetHandle, index: usize, on_rows: bool) -> PivotOutput {
        let mut output = PivotOutput::default();
        let Some((cache, layout)) = self.pivot_cache_layout(sheet, index) else {
            return output;
        };

        for line in cache.axis_lines(layout, on_rows) {
            let kind = match line.kind {
                LineKind::Item | LineKind::Label => 0,
                LineKind::Total => 1,
                LineKind::Blank => 2,
            };
            let slot = line.slot.map_or(0, |slot| slot + 1);

            for word in [kind, slot, line.items.len()] {
                output.push(&Value::Number(word as f64));
            }
            for (_, key) in line.items {
                output.push(key);
            }
        }
        output
    }

    /// Lists the rows of Excel's Show Details: ascending, counted from the source's first data row
    /// (a model source's base table). A cell without a value has none.
    pub(crate) fn pivot_detail_rows(
        &self,
        sheet: SheetHandle,
        index: usize,
        row: usize,
        column: usize,
    ) -> Vec<u32> {
        let Some((cache, layout)) = self.pivot_cache_layout(sheet, index) else {
            return Vec::new();
        };
        let path = cache.cell_path(layout, row, column);
        match (path.area, path.row_group, path.col_group) {
            (CellArea::Value, Some(row), Some(column)) => {
                cache.detail_rows(GroupPair { row, column })
            }
            _ => Vec::new(),
        }
    }

    /// Lists the buttons in output rows `start..end`: `[row, column, collapsed, depth]` each,
    /// counted from the anchor, `depth` that of the item's field.
    pub(crate) fn pivot_expand_buttons(
        &self,
        sheet: SheetHandle,
        index: usize,
        start: usize,
        end: usize,
    ) -> Vec<u32> {
        let Some((cache, layout)) = self.pivot_cache_layout(sheet, index) else {
            return Vec::new();
        };
        let buttons = cache.expand_buttons(layout, start..end).into_iter();
        buttons
            .flat_map(|one| [one.row, one.column, u32::from(one.is_collapsed), one.depth])
            .collect()
    }

    fn pivot_cache_layout(
        &self,
        sheet: SheetHandle,
        index: usize,
    ) -> Option<(&PivotCache, &PivotLayout)> {
        let pivot = self
            .pivots
            .as_deref()
            .and_then(|registry| registry.sheets.get(&sheet)?.get(index))?;
        self.answers_of(pivot)
    }

    /// Gives `#REF!` when no installed pivot is at `cell`.
    pub(crate) fn pivot_data(
        &self,
        sheet: SheetHandle,
        cell: CellKey,
        data_field: &str,
        items: &[(String, Value)],
    ) -> Result<Value, FormulaError> {
        let pivot = self
            .pivot_showing(sheet, cell)
            .filter(|pivot| pivot.error().is_none())
            .ok_or(FormulaError::Ref)?;

        let (Some((cache, layout)), Some(attempt)) = (self.answers_of(pivot), pivot.attempt) else {
            return Err(FormulaError::Ref);
        };

        let measure_value = |offset: usize| {
            settled_cell_value(
                &self.sheets[sheet],
                &self.strings,
                attempt.anchor.0 as usize + offset.div_euclid(layout.columns),
                attempt.anchor.1 as usize + offset % layout.columns,
                &self.formula_slots,
            )
        };

        cache.data_value(layout, data_field, items, &measure_value)
    }

    /// Counts since its cache was built. No value shows this measure of incremental work.
    #[cfg(test)]
    pub(crate) fn pivot_aggregate_updates(&self, sheet: SheetHandle, index: usize) -> usize {
        self.settled_cache(sheet, index).aggregate_updates
    }

    #[cfg(test)]
    pub(crate) fn pivot_output_reads(&self, sheet: SheetHandle, index: usize) -> usize {
        self.settled_cache(sheet, index).output_reads.get()
    }

    #[cfg(test)]
    fn settled_cache(&self, sheet: SheetHandle, index: usize) -> &PivotCache {
        let registry = self.pivots.as_deref().expect("the test made a pivot");
        let pivot = &registry.sheets[&sheet][index];
        pivot
            .calculation
            .cache
            .as_ref()
            .expect("a settled pivot has a cache")
    }
}

/// The cells of a pivot that places none, in row-major order.
#[derive(Default)]
pub struct PivotOutput {
    kinds: Vec<u8>,
    numbers: Vec<f64>,
    texts: Vec<String>,
    pub(super) layout: [u32; 6],
}

impl PivotOutput {
    fn push_cell_path(&mut self, cache: &PivotCache, path: &CellPath) {
        let index = |value: Option<usize>| value.map_or(0, |at| at + 1);
        let (axis, depth) = match path.field {
            Some((true, depth)) => (1, depth as usize),
            Some((false, depth)) => (2, depth as usize),
            None => (0, 0),
        };

        let row_items = path
            .row_group
            .map(|group| cache.group_items(true, group))
            .unwrap_or_default();

        let col_items = path
            .col_group
            .map(|group| cache.group_items(false, group))
            .unwrap_or_default();

        let info = [
            path.area as usize,
            index(path.slot),
            axis,
            depth,
            index(path.page_field),
            row_items.len(),
            col_items.len(),
        ];
        let items = row_items.iter().chain(&col_items);
        for word in info
            .into_iter()
            .chain(items.clone().map(|(field, _)| *field))
        {
            self.push(&Value::Number(word as f64));
        }

        for (_, key) in items {
            self.push(key);
        }
    }

    pub(in crate::store) fn push(&mut self, value: &Value) {
        let (kind, number) = match value {
            Value::Blank => (0, 0.0),
            Value::Number(number) => (1, *number),
            Value::Text(text) => {
                self.texts.push(text.to_string());
                (2, 0.0)
            }
            Value::Bool(flag) => (3, f64::from(u8::from(*flag))),
            Value::Error(error) => (4, error.slot() as f64),
        };
        self.kinds.push(kind);
        self.numbers.push(number);
    }
}

impl PivotOutput {
    pub fn take_kinds(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.kinds)
    }

    pub fn take_numbers(&mut self) -> Vec<f64> {
        std::mem::take(&mut self.numbers)
    }

    pub fn take_texts(&mut self) -> Vec<String> {
        std::mem::take(&mut self.texts)
    }

    #[must_use]
    pub fn layout(&self) -> Vec<u32> {
        self.layout.to_vec()
    }
}

impl std::fmt::Debug for PivotOutput {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PivotOutput")
            .field("cells", &self.kinds.len())
            .field("layout", &self.layout)
            .finish_non_exhaustive()
    }
}
