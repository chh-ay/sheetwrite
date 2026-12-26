use super::*;
use crate::convert::usize_from_u32;
use crate::value::types::FormulaError;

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
fn rows_of(cells: &Cells) -> Written {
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
fn random_array(random: &mut Random, size: Extent) -> (Cells, Written) {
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
            (cells, written)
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
    let rows = usize_from_u32(crate::formula::SHEET_ROWS);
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
    let rows = usize_from_u32(crate::formula::SHEET_ROWS);
    let mut builder = CellsBuilder::new(Extent { rows, columns: 1 });
    let sevens = std::iter::repeat_n(Value::Number(7.0), 8).collect();
    builder.push_columns(vec![sevens], 8);
    builder.push_tail(TailRow::Empty, rows - 8);
    let column = builder.finish();

    let counts: Vec<_> = column.runs().map(|run| run.count).collect();
    assert_eq!(counts, [8, rows - 8]);

    let row_numbers = Cells::counting(1.0, rows);
    assert_eq!(row_numbers.runs().count(), 1);
    assert_eq!(
        row_numbers.value(rows - 1, 0),
        Value::Number(as_number(rows))
    );
}
