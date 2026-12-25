//! Pivot tables.

use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;

/// The names and types of a pivot's source fields, for the field list.
#[wasm_bindgen]
#[derive(Debug)]
pub struct PivotFields(pub(crate) sheetwrite_engine::PivotFields);

/// The output cells of a pivot that places none in cells, in row-major order.
#[wasm_bindgen]
#[derive(Debug)]
pub struct PivotOutput(pub(crate) sheetwrite_engine::PivotOutput);

#[wasm_bindgen]
impl PivotFields {
    /// Surrenders the field names: header text, or `ColumnN` for a blank
    /// header. The list keeps an empty buffer afterwards.
    #[wasm_bindgen(js_name = takeNames)]
    pub fn take_names(&mut self) -> Vec<String> {
        self.0.take_names()
    }

    /// Surrenders the field types: 0 blank, 1 number, 2 text, 3 boolean,
    /// 4 mixed.
    #[wasm_bindgen(js_name = takeTypes)]
    pub fn take_types(&mut self) -> Vec<u8> {
        self.0.take_types()
    }

    /// Surrenders each field's automatic date groups, the parts Excel
    /// groups a date field by when it goes to Rows or Columns: bit 4
    /// months, 5 quarters, 6 years; 0 for a field that is not all numbers.
    #[wasm_bindgen(js_name = takeDateGroups)]
    pub fn take_date_groups(&mut self) -> Vec<u8> {
        self.0.take_date_groups()
    }
}

#[wasm_bindgen]
impl CellStore {
    /// Replaces every pivot anchored on `sheet` with the packed definitions,
    /// concatenated per pivot: `[id, sourceKind, ...source, anchorRow,
    /// anchorCol, nRows, ...rowFields, nCols, ...colFields, nValues,
    /// ...(field, aggregation, name | -1), nFilters, ...(field, nValues,
    /// ...(kind, payload)), nSort, ...(axis, field, descending), flags]`.
    /// `source` takes five slots for kind 0 (range: `sourceSheet, r0, c0, r1,
    /// c1`), 1 (table: `tableId` and four unused slots) and 2 (invalid: an
    /// absent-string marker and four unused slots). Kind 3 (model) is
    /// `tableId, nFields, ...(table, column)`. A value field with aggregation
    /// 7 shows a measure: its field slot is the text slot of the measure id.
    /// Text slots index `strings`. A pivot whose definition did not change
    /// keeps its cache. Output appears at the next recalculation. Returns
    /// `false`, changing nothing, for a malformed payload or a dead sheet.
    #[wasm_bindgen(js_name = setPivots)]
    pub fn set_pivots(&mut self, sheet: u32, numbers: &[f64], strings: Vec<String>) -> bool {
        self.0
            .store_for_old_calls()
            .set_pivots(sheet, numbers, strings)
    }

    /// One record per pivot of `sheet`, in the order sent: `[error (0 ok,
    /// else error slot + 1), rowStart, colStart, rows, cols, headerRows,
    /// labelCols, pageRows, reportCols]`. `headerRows` counts every row above
    /// the first data row, the `pageRows` report filter rows (and the blank row
    /// below them) first. `reportCols` counts the columns below those rows,
    /// which can be wider. A pivot with an error covers only its anchor, which
    /// shows the error, or nothing (0 × 0) when a source value or formula
    /// holds the anchor: that cell belongs to the user.
    #[wasm_bindgen(js_name = pivotStatus)]
    pub fn pivot_status(&self, sheet: u32) -> Vec<u32> {
        self.0.pivot_status(sheet)
    }

    /// One `[rowEnd, colEnd]` pair per pivot of `sheet`, in the order sent:
    /// the exclusive end of the output range last attempted, installed or
    /// blocked, or `[0, 0]` without one. Core grows a spreadsheet to it when
    /// the output runs past the sheet's last row or column.
    #[wasm_bindgen(js_name = pivotExtents)]
    pub fn pivot_extents(&self, sheet: u32) -> Vec<u32> {
        self.0.pivot_extents(sheet)
    }

    /// The fields of pivot `index` on `sheet`; empty while its source is
    /// invalid.
    #[wasm_bindgen(js_name = pivotFields)]
    pub fn pivot_fields(&self, sheet: u32, index: usize) -> PivotFields {
        PivotFields(self.0.pivot_fields(sheet, index))
    }

    /// The output cells of pivot `index` on `sheet`, in row-major order; empty
    /// while the pivot has no layout. It serves the pivots that place no
    /// output: those of a dashboard and the chart copies of a worksheet pivot.
    #[wasm_bindgen(js_name = pivotOutput)]
    pub fn pivot_output(&self, sheet: u32, index: usize) -> PivotOutput {
        PivotOutput(self.0.pivot_output(sheet, index))
    }

    /// The axis depth of each data row `start..end` of pivot `index` on
    /// `sheet`, counted from the first row below the header rows: 0 for the
    /// grand total, `n` for a group of the `n`th row field. A compact layout
    /// shows every row field's labels in one column; the depth names the
    /// field whose number format a label takes. Stops at the last data row;
    /// empty while the pivot has no layout.
    #[wasm_bindgen(js_name = pivotRowDepths)]
    pub fn pivot_row_depths(&self, sheet: u32, index: usize, start: usize, end: usize) -> Vec<u32> {
        self.0.pivot_row_depths(sheet, index, start, end)
    }

    /// One of core's in-grid questions about pivot `index` on `sheet`, as a
    /// `PivotOutput`'s cells, by `query`, with `at` its two numbers:
    /// `QUERY_CELL_PATH` (what output cell `at` is; see `pivot_cell_path`),
    /// `QUERY_DETAIL_ROWS` (the source rows behind value cell `at`; see
    /// `pivot_detail_rows`) or `QUERY_EXPAND_BUTTONS` (the +/- buttons in
    /// output rows `at[0]..at[1]`; see `pivot_expand_buttons`), or
    /// `QUERY_CALCULATED_COLUMN` (the values of calculated column `at[0]`,
    /// which need the DAX family; see `calculated_column_output`),
    /// `QUERY_FIELD_ITEMS` (at most `at[1]` distinct values of model source
    /// field `at[0]`; see `pivot_field_items`) or `QUERY_AXIS_LINES` (every
    /// row, or every column with `at[0]` 0; see `pivot_axis_lines`).
    /// One export in the pivot family answers all six. No cells for another
    /// query, for `at` without two numbers, or while the pivot has no layout.
    #[wasm_bindgen(js_name = pivotQuery)]
    pub fn pivot_query(&self, sheet: u32, index: usize, query: u32, at: &[u32]) -> PivotOutput {
        PivotOutput(self.0.pivot_query(sheet, index, query, at))
    }
}

#[wasm_bindgen]
impl PivotOutput {
    /// Surrenders the cell kinds: 0 blank, 1 number, 2 text, 3 boolean,
    /// 4 error. The output keeps an empty buffer afterwards.
    #[wasm_bindgen(js_name = takeKinds)]
    pub fn take_kinds(&mut self) -> Vec<u8> {
        self.0.take_kinds()
    }

    /// Surrenders, per cell, the number, the boolean as 0 or 1, or the error
    /// slot.
    #[wasm_bindgen(js_name = takeNumbers)]
    pub fn take_numbers(&mut self) -> Vec<f64> {
        self.0.take_numbers()
    }

    /// Surrenders the text cells, in order.
    #[wasm_bindgen(js_name = takeTexts)]
    pub fn take_texts(&mut self) -> Vec<String> {
        self.0.take_texts()
    }

    /// `[rows, columns, headerRows, labelCols, pageRows, reportCols]` of the
    /// output; zeros without a layout.
    #[wasm_bindgen(js_name = layout)]
    #[must_use]
    pub fn layout(&self) -> Vec<u32> {
        self.0.layout()
    }
}
