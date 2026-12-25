//! Find, filter, sort, distinct values, totals and the edge of the data.

use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;

/// Distinct-value scan result for one column: parallel kind/number/text
/// arrays, and from a counted scan the style of each value's first cell and
/// its count, whose buffers are surrendered once through the `take*` accessors.
///
/// The texts are kept end to end in one string with their UTF-16 lengths, so
/// JavaScript decodes them in one call and slices them. Decoding one string
/// per value costs about 40% of the cell editor's completion read of 100,000
/// entries.
#[wasm_bindgen]
#[derive(Debug)]
pub struct DistinctColumn(pub(crate) sheetwrite_engine::DistinctColumn);

/// The rank of each text in Excel's order, from 0. Equal texts share one.
#[wasm_bindgen(js_name = textRanks)]
#[must_use]
pub fn text_ranks(texts: Vec<String>) -> Vec<u32> {
    sheetwrite_engine::text_ranks(&texts)
}

#[wasm_bindgen]
impl CellStore {
    /// `[contains cache constructions, owned distinct strings]`.
    /// @enginePublic Benchmarks check contains-cache construction and owned distinct strings.
    #[wasm_bindgen(js_name = queryResourceStats)]
    pub fn query_resource_stats(&self) -> Vec<f64> {
        self.0.query_resource_stats()
    }

    /// Zeroes the counters that `queryResourceStats` reports.
    ///
    /// @enginePublic Reset the resource counters before each benchmark probe.
    #[wasm_bindgen(js_name = resetQueryResourceStats)]
    pub fn reset_query_resource_stats(&self) {
        self.0.reset_query_resource_stats()
    }

    /// Data-row indices whose column text contains `needle` (case-insensitive).
    #[wasm_bindgen(js_name = filterRows)]
    pub fn filter_rows(&self, sheet: u32, column: usize, needle: &str) -> Vec<u32> {
        self.0.filter_rows(sheet, column, needle)
    }

    /// The rows of `sheet` sorted by the columns `columns`, the first column
    /// deciding first. Key `i` sorts ascending unless `ascending[i]` is 0; a
    /// missing entry sorts ascending. Key `i` orders text by a custom list
    /// when `list_lengths[i]` is above 0: the next that many of
    /// `list_entries`. When `candidates` is not empty, only those rows take
    /// part. Equal rows keep their order. Empty when the sheet or a column
    /// does not exist.
    #[wasm_bindgen(js_name = sortRowsMulti)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars and typed arrays"
    )]
    pub fn sort_rows_multi(
        &self,
        sheet: u32,
        columns: &[u32],
        ascending: &[u8],
        candidates: &[u32],
        list_lengths: &[u32],
        list_entries: Vec<String>,
    ) -> Vec<u32> {
        self.0.sort_rows_multi(
            sheet,
            columns,
            ascending,
            candidates,
            list_lengths,
            list_entries,
        )
    }

    /// The rows of `sheet` that pass every column filter. Filter `i` reads
    /// column `columns[i]`, and `kinds[i]` says what it keeps:
    ///
    /// - 0, a value list: its next `num_counts[i]` numbers in `value_nums` and
    ///   next `text_counts[i]` texts in `value_texts` (booleans as `\0TRUE` and
    ///   `\0FALSE`); the low bit of `flags[i]` also keeps empty cells.
    /// - 1, text that contains its one text in `value_texts`; a nonzero
    ///   `flags[i]` matches case.
    /// - 2, numbers compared with `nums[i]`; `flags[i]` is 0 `>`, 1 `>=`, 2 `<`,
    ///   3 `<=`, 4 `=`, anything else `<>`.
    /// - 3, empty cells; 4, cells that are not empty.
    /// - 5, Excel's custom filter: its next `text_counts[i]` texts in
    ///   `value_texts` are COUNTIF criteria (`">5"`, `"=ab*"`); with the low
    ///   bit of `flags[i]` set, a row that meets any of them passes, else it
    ///   must meet all. A criterion that does not parse gives no rows.
    /// - 6, dates in some months of any year, as Excel's "All Dates in the
    ///   Period": its next `num_counts[i]` numbers in `value_nums` are the
    ///   months it keeps, 1 to 12. Numbers that are not dates and other
    ///   cells do not match.
    ///
    /// Empty when the sheet or a column does not exist.
    #[wasm_bindgen(js_name = filterRowsMulti)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars and typed arrays"
    )]
    pub fn filter_rows_multi(
        &self,
        sheet: u32,
        columns: &[u32],
        kinds: &[u8],
        flags: &[u8],
        nums: &[f64],
        num_counts: &[u32],
        text_counts: &[u32],
        value_nums: &[f64],
        value_texts: Vec<String>,
    ) -> Vec<u32> {
        self.0.filter_rows_multi(
            sheet,
            columns,
            kinds,
            flags,
            nums,
            num_counts,
            text_counts,
            value_nums,
            value_texts,
        )
    }

    /// Column aggregate over numeric cells. op: 0 sum, 1 avg, 2 min, 3 max;
    /// 4, or any other op, counts.
    #[wasm_bindgen(js_name = aggregate)]
    pub fn aggregate(&self, sheet: u32, column: usize, op: u8) -> f64 {
        self.0.aggregate(sheet, column, op)
    }

    /// Distinct resolved values of a whole column, in first-seen order.
    #[wasm_bindgen(js_name = distinctValues)]
    pub fn distinct_values(&self, sheet: u32, column: usize, limit: usize) -> DistinctColumn {
        DistinctColumn(self.0.distinct_values(sheet, column, limit))
    }

    /// Distinct resolved values of one column over the canonical data rows
    /// `start_row..end_row`, in first-seen order. The range is clipped to the
    /// sheet. With `rows`, only those rows are read, in the order given, and
    /// those outside the range are skipped: an `AutoFilter` lists the rows the
    /// other column filters keep. A zero `limit` returns every value;
    /// otherwise the scan stops at `limit` values. With `counted` it reads on
    /// past them, so each listed value's count covers every row, and it gives
    /// each value's count and first style, as the `AutoFilter` dropdown shows
    /// them; without, those stay empty.
    #[wasm_bindgen(js_name = distinctValuesInRows)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars"
    )]
    pub fn distinct_values_in_rows(
        &self,
        sheet: u32,
        column: usize,
        start_row: usize,
        end_row: usize,
        limit: usize,
        rows: Option<Vec<u32>>,
        counted: bool,
    ) -> DistinctColumn {
        DistinctColumn(
            self.0
                .distinct_values_in_rows(sheet, column, start_row, end_row, limit, rows, counted),
        )
    }

    /// Ctrl+Arrow destination: from `(row, column)` stepping by `(d_row, d_col)`
    /// (exactly one of them ±1), return the destination row (vertical moves) or
    /// column (horizontal moves), Google Sheets semantics:
    ///
    /// - current and adjacent cell non-empty → end of the contiguous non-empty
    ///   run;
    /// - otherwise → the next non-empty cell in that direction;
    /// - nothing ahead → the sheet edge.
    #[wasm_bindgen(js_name = dataEdge)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the cell and direction as numbers, without building an object per keypress"
    )]
    pub fn data_edge(&self, sheet: u32, row: usize, column: usize, d_row: i32, d_col: i32) -> u32 {
        self.0.data_edge(sheet, row, column, d_row, d_col)
    }

    /// `dataEdge` in a view order, where `order[i]` is the data row shown at
    /// view position `i` and `row` is a view position. A vertical move scans
    /// view positions and returns one; a horizontal move returns a column, as
    /// `dataEdge` does on the data row at `row`. 0 when the sheet, the
    /// position or the column does not exist.
    #[wasm_bindgen(js_name = dataEdgeOrdered)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the order, cell and direction as plain arguments, without building an object per keypress"
    )]
    pub fn data_edge_ordered(
        &self,
        sheet: u32,
        order: &[u32],
        row: usize,
        column: usize,
        d_row: i32,
        d_col: i32,
    ) -> u32 {
        self.0
            .data_edge_ordered(sheet, order, row, column, d_row, d_col)
    }

    /// Cell coordinates that Find's `query` matches, as a flat
    /// `[row, column, ...]` list. `query` takes Excel's wildcards: `*`, `?` and
    /// `~`. With `formulas`, a formula cell matches by its formula text, as in
    /// Excel's "Look in: Formulas"; otherwise every cell matches by its value.
    /// The list is row-major, then by column number, so search navigation
    /// runs top-to-bottom, left-to-right.
    #[wasm_bindgen(js_name = search)]
    #[expect(
        clippy::too_many_arguments,
        clippy::fn_params_excessive_bools,
        reason = "a WebAssembly export: JavaScript passes the sheet, columns, query and three flags as plain arguments, without building an object per call"
    )]
    pub fn search(
        &mut self,
        sheet: u32,
        columns: &[u32],
        query: &str,
        case_insensitive: bool,
        whole_cell: bool,
        formulas: bool,
    ) -> Vec<u32> {
        self.1.search(
            &self.0,
            sheet,
            columns,
            query,
            case_insensitive,
            whole_cell,
            formulas,
        )
    }

    /// Sets the number formats Find compares the formatted numbers of
    /// `sheet` by, replacing any others. `tags` names the columns' locales.
    /// `locales` packs each of them that isn't one of Excel's as `tag, decimal, group, dateSeparator, shortDate,
    /// longTime, wholeDateShowsTime` (`1`, or empty when the formula bar shows
    /// a whole date alone), then its 12 month names, 12 month abbreviations, 7 day names
    /// and 7 day abbreviations from Sunday. `styleCodes[styleId]` is the
    /// index into `codes` plus one of the style's number format, 0 for none;
    /// `columnCodes[column]` the same for the column's own format, 0 for
    /// General; `columnTags[column]` the index into `tags` plus one, 0 for
    /// US English. With `formulas`, a number is compared by the formula bar's
    /// text. Returns `false`, changing nothing, for a malformed table, and
    /// for one with a format while the text family, whose code formats, is
    /// not resident: the call asks for it, and the host sends the table again
    /// once it arrives.
    #[wasm_bindgen(js_name = findTextsFormats)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the sheet, the tables and the Look in flag as plain arguments, without building an object"
    )]
    pub fn find_texts_formats(
        &mut self,
        sheet: u32,
        locales: Vec<String>,
        tags: Vec<String>,
        codes: Vec<String>,
        style_codes: Vec<u32>,
        column_codes: Vec<u32>,
        column_tags: Vec<u32>,
        formulas: bool,
    ) -> bool {
        self.1.set_formats(
            sheet,
            locales,
            tags,
            codes,
            style_codes,
            column_codes,
            column_tags,
            formulas,
        )
    }

    /// Starts building the number texts of `sheet` for Find, dropping any
    /// others; [`Self::find_texts_build`] builds them.
    #[wasm_bindgen(js_name = findTextsStart)]
    pub fn find_texts_start(&mut self, sheet: u32) {
        self.1.start_texts(&self.0, sheet)
    }

    /// Builds the next `cells` cells' number texts. Returns whether the
    /// sheet's texts are built (or skipped, past their byte ceiling); a
    /// change to what cells hold starts them again.
    #[wasm_bindgen(js_name = findTextsBuild)]
    pub fn find_texts_build(&mut self, cells: usize) -> bool {
        self.1.build_texts(&self.0, cells)
    }

    /// Drops the number texts and the formats, as the find bar closes.
    #[wasm_bindgen(js_name = findTextsEnd)]
    pub fn find_texts_end(&mut self) {
        self.1.end()
    }
}

#[wasm_bindgen]
impl DistinctColumn {
    /// Surrenders the per-value kind tags (0 blank, 1 number, 2 text or
    /// error, 3 boolean); the column keeps an empty buffer afterwards.
    #[wasm_bindgen(js_name = takeKinds)]
    pub fn take_kinds(&mut self) -> Vec<u8> {
        self.0.take_kinds()
    }

    /// Surrenders the numeric values aligned with the `takeKinds` tags.
    #[wasm_bindgen(js_name = takeNumbers)]
    pub fn take_numbers(&mut self) -> Vec<f64> {
        self.0.take_numbers()
    }

    /// Surrenders the distinct strings aligned with the `takeKinds` tags, one
    /// string each. [`Self::take_text_joined`] with
    /// [`Self::take_text_lengths`] gives the same texts in one string.
    /// @enginePublic Published `DistinctColumn` API, kept beside the joined form for engine hosts.
    #[wasm_bindgen(js_name = takeTexts)]
    pub fn take_texts(&mut self) -> Vec<String> {
        self.0.take_texts()
    }

    /// Surrenders the distinct strings aligned with the `takeKinds` tags, end
    /// to end in one string; [`Self::take_text_lengths`] splits it.
    #[wasm_bindgen(js_name = takeTextJoined)]
    pub fn take_text_joined(&mut self) -> String {
        self.0.take_text_joined()
    }

    /// Surrenders the length of each string in [`Self::take_text_joined`], in
    /// UTF-16 code units, as JavaScript's `String.prototype.slice` counts them.
    #[wasm_bindgen(js_name = takeTextLengths)]
    pub fn take_text_lengths(&mut self) -> Vec<u32> {
        self.0.take_text_lengths()
    }

    /// Surrenders the style id of each value's first cell, one per kind tag,
    /// which gives the number format the value shows with. Empty unless the
    /// scan was counted.
    #[wasm_bindgen(js_name = takeStyles)]
    pub fn take_styles(&mut self) -> Vec<u32> {
        self.0.take_styles()
    }

    /// Surrenders how many of the scanned rows hold each value, one per kind
    /// tag. Empty unless the scan was counted.
    #[wasm_bindgen(js_name = takeCounts)]
    pub fn take_counts(&mut self) -> Vec<u32> {
        self.0.take_counts()
    }
}
