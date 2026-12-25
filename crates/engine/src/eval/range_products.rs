//! `SUMPRODUCT` over ranges of dense literal cells, read in place.
//!
//! The accumulator path materialises every argument as a list of `Value`s
//! (two 100,000-row ranges allocate about 10 MB) and then multiplies them.
//! When every argument is written as a range (`A1:A9`, not a lone cell, whose
//! text the accumulator coerces) of dense literals with one shape, this
//! kernel multiplies the stored payloads directly. It follows the accumulator
//! path's rules: text, booleans and blanks in a range count as zero, a
//! non-finite number reads as `#NUM!`, text missing from the pool as `#REF!`,
//! and the first error in item order, or the first non-finite product or
//! running total, decides the result. Items are visited in the same row-major
//! order, so the total is the same. Nothing is copied, so unlike the
//! accumulator the kernel has no cell limit, as Excel has none.

use super::matrix::written_range;
use super::preview_limits::RangeRead;
use super::range_reader::RangeReader;
use super::range_view::{LiteralColumn, LiteralColumns, RangeView};
use super::shape::Extent;
use super::value::aggregate_number;
use super::EvalPass;

use crate::calc::Ast;
use crate::cells::{payload_num, payload_str_id};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{
    string_from_pool_ref, EvalResult, FormulaError, StringStorage, Value, KIND_EMPTY, KIND_NUMBER,
    KIND_STRING,
};

#[cfg(test)]
thread_local! {
    /// Calls that took the kernel, so tests can tell it ran.
    static KERNEL_RESULTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl CellStore {
    /// `SUMPRODUCT` of `args` when each one is a range of dense literals and
    /// all have one shape. `None` keeps the accumulator path, which also
    /// reports shape and reference errors.
    ///
    /// Out of line, and named `*_family`, so its loops stay out of `eval_ast`.
    #[inline(never)]
    pub(super) fn sum_product_range_family(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        depth: usize,
    ) -> Option<EvalResult> {
        let mut ranges: Vec<LiteralColumns<'_>> = Vec::new();
        ranges.try_reserve_exact(arguments.len()).ok()?;
        let mut shape = None;

        for argument in arguments {
            let range = written_range(argument, self.name_scope(sheet))?;
            let reader = RangeView::clipped(self, range, depth).ok()?;
            reader.charge_preview(RangeRead::Typed).ok()?;
            let size = (Extent::written(range), reader.shape());
            if *shape.get_or_insert(size) != size {
                return None;
            }
            ranges.push(reader.literal_columns()?);
        }

        let (_, (rows, columns)) = shape?;
        // One cell may be empty, which is #VALUE!; the general path says so.
        if (rows, columns) == (1, 1) {
            return None;
        }

        #[cfg(test)]
        KERNEL_RESULTS.with(|calls| calls.set(calls.get() + 1));

        // Single columns of numbers and blanks go to `number_columns_total`.
        // Its only errors are a non-finite input, product or total, and each of
        // them leaves the total non-finite (an infinity stays infinite or
        // turns into NaN), which `Value::number` reads as `#NUM!`.
        if columns == 1 {
            if let Some(total) = number_columns_total(&ranges, rows) {
                return Some(Value::number(total));
            }
        }

        let total = literal_products_total(&self.strings, &ranges, rows, columns);
        Some(total.map_or_else(Value::Error, Value::number))
    }

    /// `SUMPRODUCT` of `args` when each one is a written range and all have
    /// one shape, in any storage and with formulas: the ranges are read in
    /// step, one item at a time, so nothing is copied and no cell limit
    /// applies. It answers as the accumulator path does: the first error
    /// value of the first argument that has one wins, then a non-finite
    /// product or total is `#NUM!`. `None` keeps the accumulator path, which
    /// also reports shape and reference errors.
    #[inline(never)]
    pub(super) fn sum_product_streamed_family(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Option<EvalResult> {
        let mut readers: Vec<RangeReader<'_>> = Vec::new();
        readers.try_reserve_exact(arguments.len()).ok()?;
        let mut written = None;
        for argument in arguments {
            let range = written_range(argument, self.name_scope(sheet))?;
            let reader = RangeReader::new(self, range, depth).ok()?;
            let size = Extent::written(range);
            if *written.get_or_insert(size) != size {
                return None;
            }
            if readers
                .first()
                .is_some_and(|first| first.shape() != reader.shape())
            {
                return None;
            }
            readers.push(reader);
        }
        let (rows, columns) = readers.first()?.shape();
        if (rows, columns) == (1, 1) {
            return None;
        }

        // The accumulator reads each argument whole before it multiplies, so
        // an argument's first error comes before any later argument's.
        let mut first_errors: Vec<Option<FormulaError>> = Vec::new();
        first_errors.try_reserve_exact(readers.len()).ok()?;
        first_errors.resize(readers.len(), None);
        let mut total = 0.0;
        for _ in 0..rows * columns {
            let mut product = 1.0;
            for (reader, first_error) in readers.iter_mut().zip(&mut first_errors) {
                let value = match reader.next_allow_errors(pass) {
                    Ok(Some(value)) => value,
                    Ok(None) => Value::Blank,
                    Err(error) => return Some(Value::Error(error)),
                };
                product *= streamed_factor(&value, first_error);
            }
            // A non-finite product keeps the total non-finite, which
            // `Value::number` reads as `#NUM!`.
            total += product;
        }

        Some(match first_errors.into_iter().flatten().next() {
            Some(error) => Value::Error(error),
            None => Value::number(total),
        })
    }
}

/// The `SUMPRODUCT` total of literal ranges of `rows` by `columns` cells,
/// item by item. `#NUM!` for a non-finite number, product or total, and
/// `#REF!` for text whose pool entry is gone.
fn literal_products_total(
    strings: &StringStorage,
    ranges: &[LiteralColumns<'_>],
    rows: usize,
    columns: usize,
) -> Result<f64, FormulaError> {
    let mut total = 0.0;
    for row in 0..rows {
        for column in 0..columns {
            total += literal_product(strings, ranges, row, column)?;
            if !total.is_finite() {
                return Err(FormulaError::Num);
            }
        }
    }
    Ok(total)
}

/// The product of the cells at `row` of column `column` of `ranges`, for
/// [`literal_products_total`].
fn literal_product(
    strings: &StringStorage,
    ranges: &[LiteralColumns<'_>],
    row: usize,
    column: usize,
) -> Result<f64, FormulaError> {
    let mut product = 1.0;
    for range in ranges {
        let LiteralColumn { kinds, payloads } = range.columns[column];
        product *= literal_factor(strings, kinds[row], payloads[row])?;
        if !product.is_finite() {
            return Err(FormulaError::Num);
        }
    }
    Ok(product)
}

/// A literal cell's factor: its number, or zero for anything else.
fn literal_factor(strings: &StringStorage, kind: u8, payload: u64) -> Result<f64, FormulaError> {
    match kind {
        KIND_NUMBER => Some(payload_num(payload))
            .filter(|number| number.is_finite())
            .ok_or(FormulaError::Num),
        KIND_STRING if string_from_pool_ref(strings, payload_str_id(payload)).is_none() => {
            Err(FormulaError::Ref)
        }
        _ => Ok(0.0),
    }
}

/// One argument's factor for [`CellStore::sum_product_streamed_family`]. An
/// error value counts as zero and is kept in `first_error` when it is the
/// argument's first.
fn streamed_factor(value: &Value, first_error: &mut Option<FormulaError>) -> f64 {
    match value {
        Value::Error(error) => {
            first_error.get_or_insert(*error);
            0.0
        }
        // Only a non-finite number fails here; it makes the total
        // non-finite, as the accumulator's `#NUM!`.
        Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank => {
            aggregate_number(value, true).map_or(f64::NAN, |number| number.unwrap_or(0.0))
        }
    }
}

const _: () = assert!(
    KIND_EMPTY == 0 && KIND_NUMBER == 1,
    "the slice loop tells empty and number kinds apart by their bits"
);

/// The `SUMPRODUCT` total of single columns that hold only numbers and
/// blanks, a blank counting as zero, with the products and the running total
/// in the item loop's order. `None` when a column holds anything else.
#[inline(never)]
fn number_columns_total(ranges: &[LiteralColumns<'_>], rows: usize) -> Option<f64> {
    let mut columns = Vec::new();
    columns.try_reserve_exact(ranges.len()).ok()?;
    for range in ranges {
        let LiteralColumn { kinds, payloads } = range.columns.first()?.first_rows(rows)?;
        if kinds.iter().fold(0, |any, &kind| any | kind) & !KIND_NUMBER != 0 {
            return None;
        }
        columns.push((kinds, payloads));
    }

    let factor = |kind: u8, payload: u64| {
        if kind == KIND_NUMBER {
            payload_num(payload)
        } else {
            0.0
        }
    };
    let mut total = 0.0;

    // Two ranges are the common call; zipped slices need no index checks.
    // `1.0 * a * b` rounds as `a * b`, so the product matches the item loop.
    if let [(left_kinds, left_payloads), (right_kinds, right_payloads)] = columns[..] {
        let left = left_kinds.iter().zip(left_payloads);
        let right = right_kinds.iter().zip(right_payloads);
        for ((&left_kind, &left), (&right_kind, &right)) in left.zip(right) {
            total += factor(left_kind, left) * factor(right_kind, right);
        }
        return Some(total);
    }

    for row in 0..rows {
        let mut product = 1.0;
        for &(kinds, payloads) in &columns {
            product *= factor(kinds[row], payloads[row]);
        }
        total += product;
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::KERNEL_RESULTS;

    use crate::eval::range_reader::{CellResult, LITERAL_COLUMNS_OFF};
    use crate::store::CellStore;

    const ROWS: usize = 40;

    /// Text, a logical value, a blank or a number, by position.
    fn set_mixed_cell(store: &mut CellStore, sheet: u32, row: usize, column: usize) {
        let text = ["7", "x", ""][(row + column) % 3];
        match (row * 5 + column * 3) % 5 {
            0 => store.set_string(sheet, row, column, text, 0),
            1 => store.set_bool(sheet, row, column, row.is_multiple_of(2), 0),
            2 => {}
            _ => store.set_number(
                sheet,
                row,
                column,
                (row as f64 - 11.5) * (column as f64 + 0.25),
                0,
            ),
        }
    }

    /// Columns A–E mix numbers, text, booleans and blanks; B also holds a
    /// non-finite number. F holds numbers large enough to overflow a
    /// product. G and H hold only numbers and blanks, with a non-finite
    /// number near the end of H.
    fn mixed_store() -> (CellStore, u32) {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(12, ROWS + 2);
        for row in 0..ROWS {
            for column in 0..5 {
                set_mixed_cell(&mut store, sheet, row, column);
            }
            store.set_number(sheet, row, 5, 1e200, 0);
            if row % 4 != 1 {
                store.set_number(sheet, row, 6, row as f64 * 0.3 - 2.0, 0);
            }
            if row % 3 != 2 {
                store.set_number(sheet, row, 7, 1.0 / (row as f64 + 1.5), 0);
            }
        }
        store.set_number(sheet, 17, 1, f64::NAN, 0);
        store.set_number(sheet, ROWS - 3, 7, f64::INFINITY, 0);
        (store, sheet)
    }

    fn formulas() -> Vec<String> {
        let last = ROWS;
        let half = ROWS.div_euclid(2);
        vec![
            format!("=SUMPRODUCT(A1:A{last})"),
            format!("=SUMPRODUCT(A1:A{last},C1:C{last})"),
            format!("=SUMPRODUCT(A1:A{half},C1:C{half},D1:D{half})"),
            format!("=SUMPRODUCT(A1:B{last},C1:D{last})"),
            format!("=SUMPRODUCT(A1:A{last},B1:B{last})"),
            format!("=SUMPRODUCT(B1:B{half},C1:C{half})"),
            format!("=SUMPRODUCT(F1:F{last},F1:F{last})"),
            format!("=SUMPRODUCT(D1:E{last})"),
            format!("=SUMPRODUCT(A1:A{last},C1:C{half})"),
            // Number-only columns.
            format!("=SUMPRODUCT(G1:G{half},H1:H{half})"),
            format!("=SUMPRODUCT(G1:G{last},H1:H{last})"),
            format!("=SUMPRODUCT(G1:G{half})"),
            format!("=SUMPRODUCT(G1:G{half},H1:H{half},G1:G{half})"),
            // A lone cell is a scalar argument: its numeric text counts.
            "=SUMPRODUCT(A1,F1)".to_owned(),
            "=SUMPRODUCT(A1,C1)".to_owned(),
        ]
    }

    fn results(literal_columns: bool) -> Vec<CellResult> {
        LITERAL_COLUMNS_OFF.with(|off| off.set(!literal_columns));
        let (mut store, sheet) = mixed_store();
        let sources = formulas();
        for (row, source) in sources.iter().enumerate() {
            store.set_formula(sheet, row, 8, source, 0);
        }
        store.recompute(sheet);
        LITERAL_COLUMNS_OFF.with(|off| off.set(false));

        (0..sources.len())
            .map(|row| CellResult::from(store.get_cell(sheet, row, 8)))
            .collect()
    }

    #[test]
    fn literal_sum_products_match_the_accumulator_path() {
        let accumulated = results(false);

        KERNEL_RESULTS.with(|calls| calls.set(0));
        let scanned = results(true);

        // Every formula but the mismatched shapes and the two with lone cells
        // takes the kernel.
        assert_eq!(
            KERNEL_RESULTS.with(std::cell::Cell::get),
            formulas().len() - 3
        );
        for ((source, accumulated), scanned) in formulas().iter().zip(&accumulated).zip(&scanned) {
            assert_eq!(accumulated, scanned, "{source}");
        }
    }
}
