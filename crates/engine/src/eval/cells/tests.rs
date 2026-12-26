use super::*;
use crate::cells::{encode_num, CellStorage, SourceCell};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{FormulaError, KIND_NUMBER};

/// The same numbers in every run of the tests.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) as usize % limit
    }
}

fn as_number(count: usize) -> f64 {
    f64::from(u32_from_usize(count))
}

type Written = Vec<Vec<Value>>;

/// What `cells` shows, read run by run.
fn rows_of(cells: &Cells<'_>) -> Written {
    let mut rows = Vec::new();
    for run in cells.runs() {
        assert_eq!(run.first, rows.len(), "runs follow each other");
        for row in 0..run.count {
            let shown = (0..cells.size().columns).map(|column| run.rows.value(row, column));
            rows.push(shown.collect());
        }
    }
    rows
}

/// An array of random parts, and the same rows written out.
fn random_array(random: &mut Random, size: Extent) -> (Cells<'static>, Written) {
    let mut builder = CellsBuilder::new(size);
    let mut written: Written = Vec::new();
    while written.len() < size.rows {
        let left = size.rows - written.len();
        let longest = [3, BLOCK_ROWS, 3 * BLOCK_ROWS][random.below(3)];
        let count = (1 + random.below(longest)).min(left);
        let width = 1 + random.below(size.columns);
        let value_at = |row: usize, column: usize| {
            let shown_column = column.min(width - 1);
            let number = as_number(row * 10 + shown_column);
            match (row + shown_column) % 9 {
                0 => Value::Text(number.to_string().into()),
                1 => Value::Bool(row.is_multiple_of(2)),
                2 => Value::Blank,
                3 => Value::Error(FormulaError::DivZero),
                _ => Value::Number(number),
            }
        };
        let first = written.len();
        let mut write = |added: usize, value: &dyn Fn(usize, usize) -> Value| {
            written.extend(
                (0..added).map(|row| (0..size.columns).map(|column| value(row, column)).collect()),
            );
        };

        match random.below(4) {
            0 => {
                builder.push_tail(TailRow::Empty, count);
                write(count, &|_, _| Value::Blank);
            }
            1 => {
                let row = (0..width).map(|column| value_at(first, column)).collect();
                builder.push_tail(TailRow::Same(row), count);
                write(count, &|_, column| value_at(first, column));
            }
            2 => {
                builder.push_tail(TailRow::Counting(as_number(first)), count);
                write(count, &|row, _| Value::Number(as_number(first + row)));
            }
            _ => {
                let added = count.min(BLOCK_ROWS);
                let column_values = |column| {
                    (0..added)
                        .map(|row| value_at(first + row, column))
                        .collect()
                };
                builder.push_columns((0..width).map(column_values).collect(), added);
                write(added, &|row, column| value_at(first + row, column));
            }
        }
    }
    (builder.finish(), written)
}

#[test]
fn an_array_shows_what_was_added_however_it_is_read() {
    let mut random = Random(11);
    for _ in 0..300 {
        let size = Extent {
            rows: 1 + random.below(5 * BLOCK_ROWS),
            columns: 1 + random.below(4),
        };
        let (cells, written) = random_array(&mut random, size);
        assert_eq!(rows_of(&cells), written);

        for _ in 0..20 {
            let (row, column) = (random.below(size.rows), random.below(size.columns));
            assert_eq!(cells.value(row, column), written[row][column]);
        }
    }
}

#[test]
fn a_range_shows_its_sheet_and_empty_cells_after_it() {
    const STORED_ROWS: usize = 2 * BLOCK_ROWS + 10;
    let mut sheet = CellStorage::try_new(2, STORED_ROWS).expect("a small sheet");
    for row in (0..STORED_ROWS).step_by(3) {
        let number = SourceCell::new(KIND_NUMBER, encode_num(as_number(row)), 0);
        sheet.write_cell(row, 1, number, None);
    }
    let texts = StringStorage::new();

    // From the middle of a page to the last cell, to rows past it, and past it.
    for (row_start, row_end) in [(1000, 1005), (1000, 5999), (0, 3), (4000, 4001)] {
        let range = CellRange::new(SheetHandle::from_index(0), row_start, 0, row_end, 3);
        let cells = Cells::of_range(range, &sheet, &texts).expect("a sheet held whole");
        assert_eq!(cells.range(), Some(range));
        for run in cells.runs() {
            // Two columns in the sheet, and the empty ones after them.
            if let Rows::Each(columns) = run.rows {
                assert_eq!(columns.distinct_count(), 3);
            }
        }

        for (index, shown) in rows_of(&cells).iter().enumerate() {
            let row = usize_from_u32(row_start) + index;
            let number = if row < STORED_ROWS && row.is_multiple_of(3) {
                Value::Number(as_number(row))
            } else {
                Value::Blank
            };
            assert_eq!(
                shown,
                &[Value::Blank, number, Value::Blank, Value::Blank],
                "row {row}"
            );
        }
    }
}

/// Typed numbers in A, a formula for each in B, and a spill of them in C. Every
/// column gives plain numbers, and the last one also past the range's end.
#[test]
fn a_range_of_formulas_shows_their_results() {
    const ROWS: usize = 5;
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, ROWS);
    for row in 0..ROWS {
        store.set_number(sheet, row, 0, as_number(row), 0);
        store.set_formula(sheet, row, 1, &format!("=A{}+0", row + 1), 0);
        store.set_string(sheet, row, 3, "beside the range", 0);
    }
    store.set_formula(sheet, 0, 2, "=SEQUENCE(5,1,0)", 0);
    store.recompute(sheet);
    let handle = SheetHandle::from_index(0);
    let texts = &store.strings;
    let numbers: Vec<_> = (0..ROWS)
        .map(|row| (KIND_NUMBER, encode_num(as_number(row))))
        .collect();

    for last_column in 0..3 {
        let range = CellRange::new(handle, 0, 0, 4, last_column);
        let cells =
            Cells::of_range(range, &store.sheets[handle].cells, texts).expect("a sheet held whole");
        let run = cells.runs().next().expect("rows");
        for column in 0..4 {
            assert_eq!(
                stored_column(run, column),
                numbers,
                "column {column} of a range to {last_column}"
            );
        }
    }
}

/// The kinds and payloads that `column` of these rows of a sheet gives.
fn stored_column(run: Run<'_>, column: usize) -> Vec<(u8, u64)> {
    let Rows::Each(columns) = run.rows else {
        panic!("rows of the sheet");
    };
    let ColumnRows::Each(values) = columns.column(column) else {
        panic!("a stored column");
    };
    (0..run.count).map(|row| values.cell(row)).collect()
}

#[test]
fn arrays_that_are_cut_elsewhere_give_their_rows_side_by_side() {
    let mut random = Random(12);
    for _ in 0..200 {
        let size = Extent {
            rows: 1 + random.below(5 * BLOCK_ROWS),
            columns: 2,
        };
        let (left, left_rows) = random_array(&mut random, size);
        let (right, right_rows) = random_array(&mut random, size);

        let mut next = 0;
        for run in shared_runs([&left, &right]) {
            assert_eq!(run.first, next);
            for row in [0, run.count - 1] {
                let shown = run.rows.map(|rows| rows.value(row, 1));
                assert_eq!(shown[0], left_rows[next + row][1]);
                assert_eq!(shown[1], right_rows[next + row][1]);
            }
            next += run.count;
        }
        assert_eq!(next, size.rows);
    }
}

/// Excel's rule: one row repeats down, one column across, and `#N/A` stands
/// outside a smaller array.
fn stretched(rows: &Written, row: usize, column: usize) -> Value {
    let found_row = if rows.len() == 1 { 0 } else { row };
    let found = rows.get(found_row).and_then(|cells| {
        let found_column = if cells.len() == 1 { 0 } else { column };
        cells.get(found_column).cloned()
    });
    found.unwrap_or(Value::Error(FormulaError::Na))
}

#[test]
fn a_calculation_for_each_element_stretches_its_operands() {
    let mut random = Random(13);
    for _ in 0..600 {
        // Short results have a loop of their own, so half of them are around its limit.
        let columns = 1 + random.below(4);
        #[expect(clippy::integer_division, reason = "whole rows that fit")]
        let short_rows = SHORT_CELLS / columns;
        let rows = match random.below(4) {
            0 => short_rows,
            1 => short_rows + 1,
            _ => 1 + random.below(4 * BLOCK_ROWS),
        };
        let size = Extent { rows, columns };
        let operand = |random: &mut Random| {
            let own_rows = [1, rows, 1 + random.below(rows)][random.below(3)];
            let own_columns = [1, columns, 1 + random.below(columns)][random.below(3)];
            let own_size = Extent {
                rows: own_rows,
                columns: own_columns,
            };
            let (cells, written) = random_array(random, own_size);
            (cells.shortened(), written)
        };
        let (left, left_rows) = operand(&mut random);
        let (right, right_rows) = operand(&mut random);

        // The left value, and the right one where the left is an error.
        let pick = |left: Value, right: &dyn Fn() -> Value| match left {
            Value::Error(_) => right(),
            Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank => left,
        };
        let operands = [Source::Cells(&left), Source::Cells(&right)];
        let result = calculate_elements(&operands, size, Repeats::Once, &mut |elements| {
            Ok(pick(elements.value(0), &|| elements.value(1)))
        })
        .expect("no error of its own");

        let expected: Written = (0..size.rows)
            .map(|row| {
                (0..size.columns)
                    .map(|column| {
                        let other = || stretched(&right_rows, row, column);
                        pick(stretched(&left_rows, row, column), &other)
                    })
                    .collect()
            })
            .collect();
        assert_eq!(rows_of(&result), expected);
    }
}

#[test]
fn rows_that_never_read_a_row_number_are_calculated_once() {
    let rows = usize_from_u32(crate::calc::SHEET_ROWS);
    let size = Extent { rows, columns: 1 };
    let mut empty = CellsBuilder::new(size);
    empty.push_tail(TailRow::Empty, rows);
    let column = empty.finish();
    let row_numbers = Cells::counting(1.0, rows);
    let operands = [Source::Cells(&column), Source::Cells(&row_numbers)];

    // `IF(A:A="",0,ROW(A:A))` on an empty column.
    let mut calls = 0;
    let result = calculate_elements(&operands, size, Repeats::Once, &mut |elements| {
        calls += 1;
        Ok(match elements.value(0) {
            Value::Blank => Value::Number(0.0),
            Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Error(_) => {
                elements.value(1)
            }
        })
    });

    assert_eq!(calls, 1);
    assert_eq!(
        result.expect("no error of its own").value(rows - 1, 0),
        Value::Number(0.0)
    );
}

/// The reason for the type: a whole column costs as much as its data.
#[test]
fn a_whole_column_is_as_many_runs_as_its_data() {
    let rows = usize_from_u32(crate::calc::SHEET_ROWS);
    let mut builder = CellsBuilder::new(Extent { rows, columns: 1 });
    let sevens = std::iter::repeat_n(Value::Number(7.0), 8).collect();
    builder.push_columns(vec![sevens], 8);
    builder.push_tail(TailRow::Empty, rows - 8);
    let column = builder.finish();

    let row_numbers = Cells::counting(1.0, rows);

    let counts: Vec<_> = shared_runs([&column, &row_numbers])
        .map(|run| run.count)
        .collect();
    assert_eq!(counts, [8, rows - 8]);
    assert_eq!(
        row_numbers.value(rows - 1, 0),
        Value::Number(as_number(rows))
    );
}
