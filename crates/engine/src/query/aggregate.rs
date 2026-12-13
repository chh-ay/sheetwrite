//! Whole-column aggregates: the sum, average, minimum, maximum and count of
//! the numeric cells of one column.

use super::*;

/// `aggregate` op codes; [`CellStore::aggregate`] lists every op.
const AGGREGATE_SUM: u8 = 0;
const AGGREGATE_AVERAGE: u8 = 1;
const AGGREGATE_MIN: u8 = 2;
const AGGREGATE_MAX: u8 = 3;

/// Running column aggregate. For SUM it keeps only the sum; for every other
/// op it also keeps the count, the minimum and the maximum.
struct NumericAccumulator {
    sum: f64,
    count: u32,
    min: f64,
    max: f64,
}

impl NumericAccumulator {
    const fn new() -> Self {
        Self {
            sum: 0.0,
            count: 0,
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
        }
    }

    #[inline]
    fn add(&mut self, value: f64, op: u8) {
        self.sum += value;
        if op != AGGREGATE_SUM {
            self.count += 1;
            self.min = self.min.min(value);
            self.max = self.max.max(value);
        }
    }

    /// The aggregate `op` of the added values; 0 for the average, minimum
    /// and maximum of none.
    fn result(self, op: u8) -> f64 {
        let Self {
            sum,
            count,
            min,
            max,
        } = self;
        match op {
            AGGREGATE_SUM => sum,
            AGGREGATE_AVERAGE if count > 0 => sum / f64::from(count),
            AGGREGATE_MIN if count > 0 => min,
            AGGREGATE_MAX if count > 0 => max,
            AGGREGATE_AVERAGE | AGGREGATE_MIN | AGGREGATE_MAX => 0.0,
            // COUNT is op 4; an unknown op also counts.
            _ => f64::from(count),
        }
    }
}

#[wasm_bindgen]
impl CellStore {
    /// Column aggregate over numeric cells. op: 0 sum, 1 avg, 2 min, 3 max;
    /// 4, or any other op, counts.
    #[wasm_bindgen(js_name = aggregate)]
    pub fn aggregate(&self, sheet: u32, column: usize, op: u8) -> f64 {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(handle.index()) else {
            return 0.0;
        };
        if column >= data.cells.n_cols() {
            return 0.0;
        }

        let row_count = data.cells.row_count();
        let base = column * row_count;
        let mut accumulator = NumericAccumulator::new();

        // Dense columns scan their slices directly. A run read per cell adds a
        // dirty-overlay probe, a payload load and bounds checks for cells that
        // are not numbers, which makes the scan 2.6 to 6 times slower.
        if let Some(dense) = data.cells.dense_column(column) {
            let RawCells { kinds, payloads } = dense.raw_slices();
            let numbers = kinds.iter().enumerate().filter_map(|(row, &raw)| {
                dense_number(data, &self.formula_slots, (row, column), raw, payloads[row])
            });
            for found in numbers {
                accumulator.add(found, op);
            }
            return accumulator.result(op);
        }

        // Paged runs touch each source page once, keeping eviction order
        // the same as a windowed read of this column.
        let end = base + row_count;
        let mut start = base;
        while start < end {
            let run = data.cells.run(start, end);
            let numbers = (run.start..run.end)
                .filter_map(|index| numeric_cell_value(data, index, &self.formula_slots));
            for value in numbers {
                accumulator.add(value, op);
            }
            start = run.end;
        }
        accumulator.result(op)
    }
}

/// The number a dense column's cell at (`row`, `column`) holds, with its
/// kind byte `raw` and `payload`. The kind byte decides first, so text,
/// booleans and blanks never load their payload. A formula decodes its own
/// slot and builds its key from the row and column, without the style load
/// and the divide that a general cell read costs. Like paged storage and
/// Excel, logical and blank results are not numbers, and a spilled number
/// counts.
#[inline]
fn dense_number(
    data: &SheetData,
    slots: &FormulaStore,
    (row, column): (usize, usize),
    raw: u8,
    source_payload: u64,
) -> Option<f64> {
    match source_kind(raw) {
        KIND_NUMBER => Some(f64::from_bits(source_payload)),
        KIND_FORMULA => {
            let (kind, payload) = dense_resolved(raw, source_payload);
            (!matches!(kind, KIND_STRING | KIND_BOOL | KIND_EMPTY)
                && cell_key(row, column)
                    .is_some_and(|key| formula_error_at(data, key, slots).is_none()))
            .then(|| payload_num(payload))
        }
        // A spilled value sits in a calculated slot with no source.
        KIND_EMPTY if raw != KIND_EMPTY => {
            let (kind, payload) = dense_resolved(raw, source_payload);
            (kind == KIND_NUMBER).then(|| f64::from_bits(payload))
        }
        _ => None,
    }
}
