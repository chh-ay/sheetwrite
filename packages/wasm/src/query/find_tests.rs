//! Find's scan checked against the cell-by-cell reading it replaces: every
//! query gives the same cells in the same order, on dense and local sheets,
//! with formulas, errors, edits and the columns asked for in any order.

use super::*;

/// Rows of the local sheet: more than two local pages, so runs cross pages.
const LOCAL_ROWS: usize = 9_000;
const DENSE_ROWS: usize = 300;
const COLUMNS: usize = 4;
const WORDS: [&str; 8] = [
    "apple",
    "Apple pie",
    "banana",
    "app",
    "",
    "a*b",
    "a?c",
    "~x",
];
const QUERIES: [&str; 14] = [
    "a",
    "app",
    "APPLE",
    "apple pie",
    "1",
    "12",
    "-0.5",
    "TRUE",
    "#DIV",
    "a*",
    "*e",
    "a?c",
    "~*",
    "~~x",
];

/// A deterministic xorshift generator, so a failure reproduces.
struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % bound as u64).unwrap_or_default()
    }
}

/// A sheet of `rows` rows of text, numbers, logical values, errors, blanks
/// and formulas, recalculated, with some cells edited after that.
fn mixed_store(local: bool, rows: usize) -> (CellStore, usize) {
    let mut store = CellStore::new();
    if local {
        store.set_storage_limits(0, LOCAL_ROWS * COLUMNS);
    }
    let sheet = store.add_sheet(COLUMNS, rows);
    let mut random = Random(0x2545_f491_4f6c_dd1d);
    let cells = (0..COLUMNS).flat_map(|column| (0..rows).map(move |row| (row, column)));
    for (row, column) in cells {
        set_random_cell(&mut store, sheet, (row, column), &mut random);
    }
    store.recompute(sheet);
    for edit in 0..rows / 10 {
        let row = random.below(rows);
        store.set_number(sheet, row, edit % COLUMNS, -0.5, 0);
    }
    store.recompute(sheet);
    (store, sheet)
}

fn set_random_cell(
    store: &mut CellStore,
    sheet: usize,
    (row, column): (usize, usize),
    random: &mut Random,
) {
    match random.below(9) {
        0 | 1 => store.set_string(sheet, row, column, WORDS[random.below(WORDS.len())], 0),
        2 | 3 => store.set_number(
            sheet,
            row,
            column,
            (random.below(400) as f64 - 100.0) / 8.0,
            0,
        ),
        4 => store.set_bool(sheet, row, column, random.below(2) == 0, 0),
        5 => {
            let _ = store.set_formula(sheet, row, column, "=1/0", 0);
        }
        6 => {
            let _ = store.set_formula(sheet, row, column, "=\"app\"&\"le\"", 0);
        }
        7 => {
            let _ = store.set_formula(sheet, row, column, "=12+0.5", 0);
        }
        _ => {}
    }
}

/// The cells `search` found before its scan: each cell read on its own,
/// column by column, then sorted row-major.
fn cell_by_cell(
    store: &CellStore,
    sheet: usize,
    columns: &[u32],
    query: &str,
    settings: FindSettings,
) -> Vec<u32> {
    let Some(find) = FindQuery::new(query, settings) else {
        return Vec::new();
    };
    let data = &store.sheets[sheet];
    let mut cache = MatchCache::new();
    let mut pairs = Vec::new();
    for &column in columns
        .iter()
        .filter(|&&column| (column as usize) < data.cells.n_cols())
    {
        let base = column as usize * data.cells.row_count();
        for row in 0..data.cells.row_count() {
            let cell = FilterCell {
                data,
                store,
                index: base + row,
            };
            if find.cell_matches(cell, &mut cache) {
                pairs.push((u32::try_from(row).unwrap_or_default(), column));
            }
        }
    }
    pairs.sort_unstable();
    pairs
        .into_iter()
        .flat_map(|(row, column)| [row, column])
        .collect()
}

#[test]
fn scan_finds_what_the_cell_by_cell_reading_finds() {
    let column_lists: [&[u32]; 3] = [&[0, 1, 2, 3], &[3, 1, 9, 0], &[2, 2, 0]];
    let mut failures = Vec::new();
    for (local, rows) in [(false, DENSE_ROWS), (true, LOCAL_ROWS)] {
        let (store, sheet) = mixed_store(local, rows);
        assert_eq!(
            store.sheets[sheet].cells.is_local_paged(),
            local,
            "the sheet's storage"
        );
        let settings = [false, true].into_iter().flat_map(|case_insensitive| {
            [false, true].into_iter().flat_map(move |whole_cell| {
                [LookIn::Values, LookIn::Formulas].map(|look_in| FindSettings {
                    case_insensitive,
                    whole_cell,
                    look_in,
                })
            })
        });
        let cases = settings.flat_map(|settings| {
            QUERIES
                .into_iter()
                .flat_map(move |query| column_lists.map(move |columns| (settings, query, columns)))
        });
        for (settings, query, columns) in cases {
            let formulas = settings.look_in == LookIn::Formulas;
            let found = store.search(
                sheet,
                columns,
                query,
                settings.case_insensitive,
                settings.whole_cell,
                formulas,
            );
            if found != cell_by_cell(&store, sheet, columns, query, settings) {
                failures.push(format!(
                    "local={local} {query:?} columns={columns:?} case_insensitive={} whole_cell={} formulas={formulas}",
                    settings.case_insensitive, settings.whole_cell
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
