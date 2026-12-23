use super::*;
use crate::sheet_handle::SheetHandle;
use crate::types::{KIND_EMPTY, KIND_NUMBER};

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

/// Rows of values. A cell that isn't loaded is `None`.
type Written = Vec<Vec<Option<Value>>>;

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
        let number =
            |row: usize, column: usize| Value::Number(as_number(row * 10 + column.min(width - 1)));
        let first = written.len();
        let mut write = |added: usize, value: &dyn Fn(usize, usize) -> Value| {
            written.extend((0..added).map(|row| {
                (0..size.columns)
                    .map(|column| Some(value(row, column)))
                    .collect()
            }));
        };

        match random.below(4) {
            0 => {
                builder.push_tail(TailRow::Empty, count);
                write(count, &|_, _| Value::Blank);
            }
            1 => {
                let row = (0..width).map(|column| number(first, column)).collect();
                builder.push_tail(TailRow::Same(row), count);
                write(count, &|_, column| number(first, column));
            }
            2 => {
                builder.push_tail(TailRow::Counting(as_number(first)), count);
                write(count, &|row, _| Value::Number(as_number(first + row)));
            }
            _ => {
                let added = count.min(BLOCK_ROWS);
                let column_values =
                    |column| (0..added).map(|row| number(first + row, column)).collect();
                builder.push_columns((0..width).map(column_values).collect(), added);
                write(added, &|row, column| number(first + row, column));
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
fn a_range_reads_its_pages_and_empty_cells_after_them() {
    let kinds: Vec<u8> = (0..BLOCK_ROWS)
        .map(|row| {
            if row % 3 == 0 {
                KIND_EMPTY
            } else {
                KIND_NUMBER
            }
        })
        .collect();
    let payloads: Vec<u64> = (0..BLOCK_ROWS)
        .map(|row| as_number(row).to_bits())
        .collect();
    let texts = StringStorage::new();
    // The last page is shorter, and the range has two columns more than it.
    let page = |rows: usize| {
        let stored = Column::Stored {
            kinds: &kinds[..rows],
            payloads: &payloads[..rows],
            texts: &texts,
        };
        Block::Columns([stored, Column::Same(Value::Blank)].into_iter().collect())
    };
    let row_start: u32 = 1000;
    let range = CellRange::new(SheetHandle::from_index(0), row_start, 0, 5999, 2);
    let pages = [page(BLOCK_ROWS), Block::NotLoaded, page(10)];
    let stored_rows = 3 * BLOCK_ROWS - usize_from_u32(row_start);

    let cells = Cells::of_range(range, pages.into_iter().collect(), stored_rows);
    assert_eq!(cells.source(), Some(range));

    let expected = |row: usize, column: usize| {
        let (page, place) = (row.div_euclid(BLOCK_ROWS), row % BLOCK_ROWS);
        let is_stored = page == 0 || page == 2 && place < 10;
        match page {
            1 => None,
            _ if column == 0 && is_stored && place % 3 != 0 => {
                Some(Value::Number(as_number(place)))
            }
            _ => Some(Value::Blank),
        }
    };
    for (index, shown) in rows_of(&cells).iter().enumerate() {
        let row = usize_from_u32(row_start) + index;
        let wanted: Vec<_> = (0..3).map(|column| expected(row, column)).collect();
        assert_eq!(shown, &wanted, "row {row}");
        assert_eq!(cells.value(index, 0), wanted[0], "row {row}");
    }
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

/// The reason for the type: a whole column costs as much as its data.
#[test]
fn a_whole_column_is_as_many_runs_as_its_data() {
    let rows = usize_from_u32(crate::calc::SHEET_ROWS);
    let mut builder = CellsBuilder::new(Extent { rows, columns: 1 });
    builder.push_columns(Few::one(vec![Value::Number(7.0); 8]), 8);
    builder.push_tail(TailRow::Empty, rows - 8);
    let column = builder.finish();

    let row_numbers = Cells::counting(1.0, rows);

    let counts: Vec<_> = shared_runs([&column, &row_numbers])
        .map(|run| run.count)
        .collect();
    assert_eq!(counts, [8, rows - 8]);
    assert_eq!(
        row_numbers.value(rows - 1, 0),
        Some(Value::Number(as_number(rows)))
    );
}
