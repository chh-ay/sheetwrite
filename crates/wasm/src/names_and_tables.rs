//! Names, tables and the relationships between tables.

use wasm_bindgen::prelude::*;

use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_engine::{NameInput, NameRefusal, NameTarget};

use crate::cell_store::CellStore;
use crate::moving_cells::edit_made_by;

#[wasm_bindgen]
impl CellStore {
    /// Define names: `strings` has the name and its formula for each, and
    /// `numbers` its scope (a sheet handle, or -1 for the workbook), then the
    /// sheet of its range, or -1 for a formula, and the range's first row and
    /// column and last row and column. A formula has its leading `=`, and its
    /// relative references are relative to A1.
    ///
    /// Each name replaces the one with its name and scope. The formulas that
    /// use them are bound again and calculated once, so many names belong in
    /// one call.
    ///
    /// Returns the names left out as pairs: the place among the names given,
    /// and the reason: 1 formulas can't use the name, 2 a table has it, 3 the
    /// sheet of its scope or range is missing, 4 the formula doesn't parse or
    /// names a missing sheet, 5 the range is not on the sheet.
    #[wasm_bindgen(js_name = setNames)]
    pub fn set_names(&mut self, strings: Vec<String>, numbers: &[i32]) -> Vec<u32> {
        let texts = strings.as_chunks::<2>().0;
        let places = numbers.as_chunks::<6>().0;
        let names: Vec<_> = texts
            .iter()
            .zip(places)
            .map(|([name, formula], place)| name_input(name, formula, *place))
            .collect();

        let refused = self.0.store_for_old_calls().set_names(&names).into_iter();
        refused
            .flat_map(|name| [u32_from_usize(name.index), refusal_code(name.reason)])
            .collect()
    }

    /// The formula of the defined name `name` in `scope` (-1 for the
    /// workbook), or nothing when the name holds no formula there. A sheet
    /// rename, a sheet removal or a row or column edit can rewrite it.
    #[wasm_bindgen(js_name = namedFormulaSource)]
    pub fn named_formula_source(&self, name: &str, scope: i32) -> Option<String> {
        self.0.named_formula_source(name, scope)
    }

    /// Remove the defined name `name` in `scope` (-1 for the workbook),
    /// whether it refers to a range or holds a formula.
    #[wasm_bindgen(js_name = removeNamedRange)]
    pub fn remove_named_range(&mut self, name: &str, scope: i32) -> bool {
        self.0.store_for_old_calls().remove_named_range(name, scope)
    }

    /// Replaces every relationship, measure, calculated column and date
    /// column with the packed definitions: five strings each, `[id,
    /// fromTable, fromColumn, toTable, toColumn]`, by stable table and column
    /// IDs, `[id, homeTable, formula, "", name]` for a measure, `[id,
    /// homeTable, formula, "\0", name]` for a calculated column, or `[id,
    /// table, column, "\u{1}", ""]` for the date column of a date table.
    /// `inactive` lists the record indices of the inactive relationships,
    /// which filters follow only where a measure's `USERELATIONSHIP` turns
    /// them on. Returns `false`, changing nothing, for a malformed payload.
    #[wasm_bindgen(js_name = setRelationships)]
    pub fn set_relationships(&mut self, strings: Vec<String>, inactive: Vec<u32>) -> bool {
        self.0
            .store_for_old_calls()
            .set_relationships(strings, inactive)
    }

    /// `[code, firstRow, secondRow, unmatched]` for the relationship with
    /// `id`, or an empty array for an unknown ID. Codes: 0 ok, 1 missing
    /// table, 2 missing column, 3 and 4 a key of the wrong kind on the one
    /// or the many side (`firstRow`), 5 a duplicate one-side key (both
    /// rows). Rows are data-row offsets in their table. `unmatched` counts
    /// the non-blank many-side keys that match no one-side row. The keys
    /// are checked now, from the settled cell values.
    #[wasm_bindgen(js_name = relationshipStatus)]
    pub fn relationship_status(&self, id: &str) -> Vec<u32> {
        self.0.relationship_status(id)
    }

    /// The `relationshipStatus` record of a relationship that is not saved:
    /// the keys of `fromTable`'s `fromColumn` (the many side) checked against
    /// those of `toTable`'s `toColumn` (the one side). A caller checks a
    /// relationship with it before committing one. Empty while the pivot
    /// family is not loaded; the call asks for it.
    #[wasm_bindgen(js_name = relationshipKeyStatus)]
    pub fn relationship_key_status(
        &self,
        from_table: String,
        from_column: String,
        to_table: String,
        to_column: String,
    ) -> Vec<u32> {
        self.0
            .relationship_key_status(from_table, from_column, to_table, to_column)
    }

    /// Adds the read-only table `id`, or replaces the one with that ID, with
    /// `rows` data rows and the columns `columnIds`, whose values come with
    /// the `setStored…Column` calls; until then a column reads as blank.
    /// Returns `false`, changing nothing, past the table or column limits.
    ///
    /// @enginePublic Core's store sends an imported workbook's stored tables with this.
    #[wasm_bindgen(js_name = setStoredTable)]
    pub fn set_stored_table(
        &mut self,
        id: String,
        name: String,
        rows: u32,
        column_ids: Vec<String>,
    ) -> bool {
        self.0
            .store_for_old_calls()
            .set_stored_table(id, name, rows, column_ids)
    }

    /// Sets column `column` of stored table `table` to text: `ids` holds
    /// Excel's data identifier of each row (2 blank, `k` from 3 the text
    /// `k - 3`), and text `i` is `text` from the end of text `i - 1` (0 for
    /// the first) to `ends[i]`, in UTF-16 code units. Returns `false`,
    /// changing nothing, for an unknown table or column or identifiers that
    /// do not fit.
    ///
    /// @enginePublic Core's store sends a stored table's text columns with this.
    #[wasm_bindgen(js_name = setStoredTextColumn)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars and typed arrays"
    )]
    pub fn set_stored_text_column(
        &mut self,
        table: &str,
        column: u32,
        ids: Vec<i32>,
        text: String,
        ends: Vec<u32>,
    ) -> bool {
        self.0
            .store_for_old_calls()
            .set_stored_text_column(table, column, ids, text, ends)
    }

    /// Sets column `column` of stored table `table` to numbers by data
    /// identifier: `k` from 3 is `numbers[k - 3]`. `kind` 1 reads 0 and 1 as
    /// FALSE and TRUE. See [`Self::set_stored_text_column`].
    ///
    /// @enginePublic Core's store sends a stored table's number columns with this.
    #[wasm_bindgen(js_name = setStoredNumberColumn)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars and typed arrays"
    )]
    pub fn set_stored_number_column(
        &mut self,
        table: &str,
        column: u32,
        kind: u8,
        ids: Vec<i32>,
        numbers: Vec<f64>,
    ) -> bool {
        self.0
            .store_for_old_calls()
            .set_stored_number_column(table, column, kind, ids, numbers)
    }

    /// Sets column `column` of stored table `table` to Excel's value
    /// encoding: identifier `k` from 3 is `(k + base) / magnitude`. See
    /// [`Self::set_stored_number_column`].
    ///
    /// @enginePublic Core's store sends a stored table's value-encoded columns with this.
    #[wasm_bindgen(js_name = setStoredArithmeticColumn)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars and typed arrays"
    )]
    pub fn set_stored_arithmetic_column(
        &mut self,
        table: &str,
        column: u32,
        kind: u8,
        ids: Vec<i32>,
        base: f64,
        magnitude: f64,
    ) -> bool {
        self.0
            .store_for_old_calls()
            .set_stored_arithmetic_column(table, column, kind, ids, base, magnitude)
    }

    /// Add the table `id`, or replace it unless `is_new`, over the cells
    /// `row_start..=row_end`, `col_start..=col_end` of `sheet`: one column
    /// per entry of `column_ids`, named by `column_names`, with an optional
    /// header row and totals row. The formulas that use the table, or that
    /// waited for a table of this name, are bound again. Rejects a new table
    /// with a taken id, one to replace that isn't on `sheet`, an empty
    /// or over-long id or name, a name that is not formula-safe or that a
    /// defined name or another table has, a removed sheet, a range outside
    /// the sheet or whose width differs from the column count, repeated
    /// column ids or names, and a range that overlaps another table.
    #[wasm_bindgen(js_name = setTable)]
    #[expect(
        clippy::too_many_arguments,
        clippy::fn_params_excessive_bools,
        reason = "wasm-bindgen export: JS passes flat scalars, typed arrays and booleans"
    )]
    pub fn set_table(
        &mut self,
        id: &str,
        name: &str,
        sheet: u32,
        row_start: usize,
        col_start: usize,
        row_end: usize,
        col_end: usize,
        header_row: bool,
        totals_row: bool,
        column_ids: Vec<String>,
        column_names: Vec<String>,
        made_by_peer: bool,
        is_new: bool,
    ) -> bool {
        let store = self.0.store_for_old_calls();

        is_new != store.has_table(id)
            && store.set_table(
                id,
                name,
                sheet,
                row_start,
                col_start,
                row_end,
                col_end,
                header_row,
                totals_row,
                column_ids,
                column_names,
                edit_made_by(made_by_peer),
            )
    }

    /// Remove the table `id`. Its references in formulas become `#REF!`.
    /// Returns whether the table existed.
    #[wasm_bindgen(js_name = removeTable)]
    pub fn remove_table(&mut self, id: &str) -> bool {
        self.0.store_for_old_calls().remove_table(id)
    }
}

/// One name of [`CellStore::set_names`]: a formula when its range has no sheet.
fn name_input<'a>(
    name: &'a str,
    formula: &'a str,
    [scope, sheet, corners @ ..]: [i32; 6],
) -> NameInput<'a> {
    // A negative row or column is past every sheet, so the engine refuses it.
    let line = |number| usize::try_from(number).unwrap_or(usize::MAX);
    let target =
        u32::try_from(sheet).map_or(NameTarget::Formula(formula), |on| NameTarget::Range {
            sheet: on,
            corners: corners.map(line),
        });
    NameInput {
        name,
        scope,
        target,
    }
}

const fn refusal_code(reason: NameRefusal) -> u32 {
    match reason {
        NameRefusal::Spelling => 1,
        NameRefusal::Table => 2,
        NameRefusal::Sheet => 3,
        NameRefusal::Formula => 4,
        NameRefusal::Range => 5,
    }
}
