//! A structural edit, the edit back and the formulas that it lost give the
//! workbook as it was.

use super::lost_formulas::CellBefore;
use super::names::DefinedName;
use super::*;
use sheetwrite_base::Axis;
use sheetwrite_document::MadeBy;

const ROWS: usize = 12;
const COLUMNS: usize = 6;

/// A small xorshift generator, so a failing seed names one sequence.
struct Random(u32);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 5) as usize % limit
    }

    fn pick<'a>(&mut self, options: &[&'a str]) -> &'a str {
        options[self.below(options.len())]
    }

    fn cell(&mut self) -> String {
        let column = self.pick(&["A", "b", "C", "$D", "E", "f"]);
        let row = 1 + self.below(ROWS);
        format!("{column}{}{row}", self.pick(&["", "$"]))
    }

    fn reference(&mut self) -> String {
        let sheet = self.pick(&["", "", "Data!", "data!", "'My Calc'!", "Calc2!"]);
        let (first, last) = (self.cell(), self.cell());
        match self.below(6) {
            0 | 1 => format!("{sheet}{first}"),
            2 => format!("{sheet}b:D"),
            3 => format!("{sheet}2:5"),
            _ => format!("{sheet}{first}:{last}"),
        }
    }

    /// A formula that reads the table as a whole, by one column, or by a span
    /// of columns in either order.
    fn table_formula(&mut self) -> String {
        self.pick(&[
            "=SUM(sales[qty])",
            "=COUNTA(Sales)",
            "=COUNTA(Sales[[#All],[Item]:[Qty]])",
            "=COUNTA(Sales[[Qty]:[Item]])",
            "=COUNTA(Sales[#Headers])",
        ])
        .to_owned()
    }

    fn formula(&mut self) -> String {
        let (one, two) = (self.reference(), self.reference());
        match self.below(6) {
            0 => format!("=sum( {one},{two} )"),
            1 => format!("=SUM({one}) + 1"),
            2 => format!("=COUNT({one})*Rate"),
            3 => self.table_formula(),
            4 => format!("=Total-counta({two})"),
            _ => format!("=IF(TRUE,SUM({one}),{two})"),
        }
    }
}

struct Book {
    store: CellStore,
    sheets: [u32; 3],
    rate_row: usize,
}

impl Book {
    fn new(random: &mut Random) -> Self {
        let mut store = CellStore::new();
        let sheets = ["Data", "My Calc", "Calc2"].map(|name| {
            let sheet = store.add_sheet(COLUMNS, ROWS);
            store.set_sheet_name(sheet, name, name);
            sheet
        });
        store.begin_mutation();
        for (row, text) in ["Item", "Qty"].into_iter().enumerate() {
            store.set_string(sheets[0], 3, row + 1, text, 0);
        }
        store.commit_sources();
        let rate_row = random.below(ROWS);
        let mut book = Self {
            store,
            sheets,
            rate_row,
        };
        book.define();
        let store = &mut book.store;
        store.begin_mutation();
        for _ in 0..24 {
            let (sheet, row, column) = (
                sheets[random.below(3)],
                random.below(ROWS),
                random.below(COLUMNS),
            );
            if sheet == sheets[0] && (3..7).contains(&row) {
                continue;
            }
            store.set_formula(sheet, row, column, &random.formula(), 0);
        }
        store.commit_sources();
        book
    }

    /// The names and the table, which the host keeps and defines again itself.
    fn define(&mut self) {
        assert!(self.store.set_table(
            "t",
            "Sales",
            self.sheets[0],
            3,
            1,
            6,
            2,
            true,
            false,
            vec!["item".into(), "qty".into()],
            vec!["Item".into(), "Qty".into()],
            MadeBy::ThisPerson,
        ));
        assert!(self.store.set_named_range(
            "Rate",
            -1,
            self.sheets[0],
            self.rate_row,
            1,
            self.rate_row,
            1
        ));
        assert!(self
            .store
            .set_named_range("Block", -1, self.sheets[1], 2, 1, 6, 3));
        assert!(self
            .store
            .set_named_formula("Total", -1, "=SUM(data!$a$2:$A$9)"));
    }

    fn restore(&mut self, lost: Vec<CellBefore>) {
        self.define();

        for CellBefore { at, source } in lost {
            let (row, column) = (at.row as usize, at.column as usize);

            self.store
                .set_formula(at.sheet.raw(), row, column, &source, 0);
        }
    }

    /// Every formula with its value, and every name and table.
    fn read(&self) -> Vec<String> {
        let mut out = Vec::new();
        for sheet in self.sheets {
            let width = columns(&self.store, sheet);
            let cells = (0..self.store.row_count(sheet))
                .flat_map(|row| (0..width).map(move |column| (row, column)));

            out.extend(cells.filter_map(|(row, column)| self.read_cell(sheet, row, column)));
        }

        for (slot, table) in self.store.bindings.tables.iter() {
            out.push(format!("{slot} {table:?}"));
        }

        for (scope, name, definition) in self.store.bindings.names.definitions() {
            out.push(match definition {
                DefinedName::Range(range) => format!("{scope:?} {name} {range:?}"),
                DefinedName::Formula(_) => {
                    let source = self.store.named_formula_source(name, -1);
                    format!("{scope:?} {name} {source:?}")
                }
            });
        }

        out
    }

    /// The formula and value of a cell; `None` for a blank one.
    fn read_cell(&self, sheet: u32, row: usize, column: usize) -> Option<String> {
        let source = self.store.formula_source(sheet, row, column);
        let value = self.store.get_cell(sheet, row, column);
        if source.is_none() && value.kind() == KIND_EMPTY {
            return None;
        }

        Some(format!(
            "{sheet} {row} {column} {source:?} {} {} {:?}",
            value.kind(),
            value.num(),
            value.string()
        ))
    }
}

#[test]
fn an_edit_back_and_the_lost_formulas_restore_the_workbook() {
    for seed in 1..=RUNS {
        let mut random = Random(seed.wrapping_mul(2_654_435_761) | 1);
        let mut book = Book::new(&mut random);
        for _ in 0..4 {
            let sheet = book.sheets[random.below(3)];
            let handle = SheetHandle::from_raw(sheet);
            let axis = [Axis::Row, Axis::Column][random.below(2)];
            let length = match axis {
                Axis::Row => book.store.row_count(sheet),
                Axis::Column => columns(&book.store, sheet),
            };
            let at = random.below(length);
            let count = 1 + random.below(2);
            let expected = book.read();
            let inserts = random.below(2) == 0;

            book.store.begin_mutation();
            let removed = removed_cells(&book.store, sheet, axis, at, count);
            let made = if inserts {
                book.store
                    .insert_lines(handle, axis, at, count, MadeBy::ThisPerson)
            } else {
                book.store
                    .remove_lines(handle, axis, at, count, MadeBy::ThisPerson)
            };
            book.store.commit_sources();
            let edited = book.read();
            let Some(lost) = made else {
                assert_eq!(edited, expected, "refused by the table in seed {seed}");
                continue;
            };

            book.store.begin_mutation();
            let back = if inserts {
                book.store
                    .remove_lines(handle, axis, at, count, MadeBy::ThisPerson)
            } else {
                book.store.insert_lines(
                    handle,
                    axis,
                    at,
                    count.min(length - at),
                    MadeBy::ThisPerson,
                )
            };
            assert!(back.is_some(), "the edit back fits");
            if !inserts {
                put_back(&mut book.store, sheet, &removed);
            }
            book.restore(lost);
            book.store.commit_sources();
            let restored = book.read();
            let first = (0..expected.len().max(restored.len()))
                .find(|&line| expected.get(line) != restored.get(line));
            assert_eq!(
                first.map(|line| (expected.get(line), restored.get(line))),
                None,
                "seed {seed}, sheet {sheet}, columns {}, at {at}, count {count}, inserts {inserts}\nedited {edited:#?}",
                matches!(axis, Axis::Column)
            );
        }
    }
}

fn columns(store: &CellStore, sheet: u32) -> usize {
    store.sheets[SheetHandle::from_raw(sheet)].cells.n_cols()
}

/// Runs of the comparison; one takes well under a millisecond.
const RUNS: u32 = 500;

/// A removed cell: its row, its column and what it held.
type RemovedCell = (usize, usize, Option<String>, CellOut);

/// The cells of the removed lines, which the record leaves to its caller.
fn removed_cells(
    store: &CellStore,
    sheet: u32,
    axis: Axis,
    at: usize,
    count: usize,
) -> Vec<RemovedCell> {
    let mut cells = Vec::new();
    for row in 0..store.row_count(sheet) {
        for column in 0..columns(store, sheet) {
            let line = match axis {
                Axis::Row => row,
                Axis::Column => column,
            };
            if (at..at + count).contains(&line) {
                cells.push((
                    row,
                    column,
                    store.formula_source(sheet, row, column),
                    store.get_cell(sheet, row, column),
                ));
            }
        }
    }
    cells
}

fn put_back(store: &mut CellStore, sheet: u32, cells: &[RemovedCell]) {
    for (row, column, source, value) in cells {
        match (source, value.string()) {
            (Some(text), _) => {
                store.set_formula(sheet, *row, *column, text, 0);
            }
            (None, Some(text)) => store.set_string(sheet, *row, *column, &text, 0),
            (None, None) => {}
        }
    }
}
