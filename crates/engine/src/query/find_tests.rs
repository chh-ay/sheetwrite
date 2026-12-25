//! Find's scan checked against the cell-by-cell reading it replaces: every
//! query gives the same cells in the same order, on dense and local sheets,
//! with formulas, errors, edits and the columns asked for in any order.

use super::*;
use crate::convert::{f64_from_usize, u32_from_usize};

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
const QUERIES: [&str; 18] = [
    "a",
    "app",
    "APPLE",
    "apple pie",
    "1",
    "12",
    ".",
    "-",
    "-0.5",
    ".375",
    "12.5",
    "TRUE",
    "#DIV",
    "a*",
    "*e",
    "a?c",
    "~*",
    "~~x",
];

/// How far the find bar has built a sheet's number texts.
#[derive(Clone, Copy, Debug)]
enum Texts {
    /// Not started: every number's text is written as it is compared.
    Cold,
    /// Part built: the first columns and part of the next.
    Part,
    /// Every column built.
    Warm,
}

const TEXT_STATES: [Texts; 3] = [Texts::Cold, Texts::Part, Texts::Warm];

fn build_texts(session: &mut FindSession, store: &CellStore, sheet: u32, state: Texts) {
    session.end();
    let rows = store.sheets[SheetHandle::from_raw(sheet)].cells.row_count();
    match state {
        Texts::Cold => {}
        Texts::Part => {
            session.start_texts(store, sheet);
            session.build_texts(store, rows + rows.div_euclid(2) + 7);
        }
        Texts::Warm => {
            session.start_texts(store, sheet);
            while !session.build_texts(store, rows.div_euclid(3) + 1) {}
            assert!(session.built_text_bytes() > 0, "the texts are built");
        }
    }
}

/// A deterministic xorshift generator, so a failure reproduces.
struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        let modulus = u64::try_from(bound).unwrap_or(u64::MAX);
        usize::try_from(self.0 % modulus).unwrap_or_default()
    }
}

/// A sheet of `rows` rows of text, numbers, logical values, errors, blanks
/// and formulas, recalculated, with some cells edited after that. Formulas
/// fill only the first third of the rows, so a local sheet's later pages
/// hold only plain values; there the last column holds only numbers, one
/// of them infinite.
fn mixed_store(local: bool, rows: usize) -> (CellStore, u32) {
    let mut store = CellStore::new();
    if local {
        store.set_dense_cells_max(0);
    }
    let sheet = store.add_sheet(COLUMNS, rows);
    let mut random = Random(0x2545_f491_4f6c_dd1d);
    let cells = (0..COLUMNS).flat_map(|column| (0..rows).map(move |row| (row, column)));
    for (row, column) in cells {
        if row < rows.div_euclid(3) {
            set_random_cell(&mut store, sheet, (row, column), &mut random);
        } else if column == COLUMNS - 1 {
            let number = (f64_from_usize(random.below(4000)) - 1000.0) / 8.0;
            store.set_number(sheet, row, column, number, 0);
        } else {
            set_random_literal(&mut store, sheet, (row, column), &mut random);
        }
    }
    store.set_number(sheet, rows - 2, COLUMNS - 1, f64::INFINITY, 0);
    store.recompute(sheet);
    for edit in 0..rows.div_euclid(10) {
        let row = random.below(rows);
        store.set_number(sheet, row, edit % COLUMNS, -0.5, 0);
    }
    store.recompute(sheet);
    (store, sheet)
}

/// Sets a random plain value, or leaves the cell blank.
fn set_random_literal(
    store: &mut CellStore,
    sheet: u32,
    (row, column): (usize, usize),
    random: &mut Random,
) {
    match random.below(5) {
        0 => store.set_string(sheet, row, column, WORDS[random.below(WORDS.len())], 0),
        1 | 2 => store.set_number(
            sheet,
            row,
            column,
            (f64_from_usize(random.below(400)) - 100.0) / 8.0,
            0,
        ),
        3 => store.set_bool(sheet, row, column, random.below(2) == 0, 0),
        _ => {}
    }
}

fn set_random_cell(
    store: &mut CellStore,
    sheet: u32,
    (row, column): (usize, usize),
    random: &mut Random,
) {
    match random.below(9) {
        0 | 1 => store.set_string(sheet, row, column, WORDS[random.below(WORDS.len())], 0),
        2 | 3 => store.set_number(
            sheet,
            row,
            column,
            (f64_from_usize(random.below(400)) - 100.0) / 8.0,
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

/// The cells `search` must find, read the slow way: each cell on its own,
/// column by column, then sorted row-major.
fn cell_by_cell(
    store: &CellStore,
    sheet: u32,
    columns: &[u32],
    query: &str,
    settings: FindSettings,
) -> Vec<u32> {
    let Some(find) = FindQuery::new(query, settings) else {
        return Vec::new();
    };
    let data = &store.sheets[SheetHandle::from_raw(sheet)];
    let mut cache = MatchCache::new();
    let mut pairs = Vec::new();
    for &column in columns
        .iter()
        .filter(|&&column| usize_from_u32(column) < data.cells.n_cols())
    {
        let base = usize_from_u32(column) * data.cells.row_count();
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
    pairs.into_iter().flat_map(<[u32; 2]>::from).collect()
}

/// One search: the query, whether it ignores case, whole cell, formulas.
type Search = (&'static str, bool, bool, bool);
/// What a sequence of searches does to the store and its session before the
/// search at an index.
type Between<'a> = dyn FnMut(&mut CellStore, &mut FindSession, usize) + 'a;

/// `searches` in order on `store`, each checked against the cell-by-cell
/// reading; `between` runs before the search at its index.
fn check_sequence(
    (store, session): (&mut CellStore, &mut FindSession),
    sheet: u32,
    searches: &[Search],
    between: &mut Between<'_>,
) -> Vec<String> {
    let columns = [0, 1, 2, 3];
    let mut failures = Vec::new();
    for (step, &(query, case_insensitive, whole_cell, formulas)) in searches.iter().enumerate() {
        between(store, session, step);
        let found = session.search(
            store,
            sheet,
            &columns,
            query,
            case_insensitive,
            whole_cell,
            formulas,
        );
        let settings = FindSettings {
            case_insensitive,
            whole_cell,
            look_in: if formulas {
                LookIn::Formulas
            } else {
                LookIn::Values
            },
        };
        if found != cell_by_cell(store, sheet, &columns, query, settings) {
            failures.push(format!(
                "step {step}: {query:?} case_insensitive={case_insensitive} whole_cell={whole_cell} formulas={formulas}"
            ));
        }
    }
    failures
}

/// Typing a query letter by letter re-reads only the last matches; every
/// step finds what a fresh scan finds: as letters are added, with
/// wildcards, `~`, a case or Look in switch, after an edit, and after a
/// renamed sheet changes formula text without changing a value.
#[test]
fn narrowed_searches_find_what_a_fresh_scan_finds() {
    let typed: [Search; 6] = [
        ("a", true, false, true),
        ("ap", true, false, true),
        ("app", true, false, true),
        ("appl", true, false, true),
        ("apple", true, false, true),
        ("apple pie", true, false, true),
    ];
    let switches: [Search; 10] = [
        ("a", true, false, true),
        ("a*", true, false, true),
        ("a*e", true, false, true),
        ("a?", true, false, true),
        ("~", true, false, true),
        ("~x", true, false, true),
        ("Ap", false, false, true),
        ("App", true, false, true),
        ("App", true, false, false),
        ("Appl", true, true, false),
    ];
    let digits: [Search; 5] = [
        ("1", true, false, false),
        ("12", true, false, false),
        ("12.", true, false, false),
        ("12.5", true, false, false),
        ("12.5", true, true, false),
    ];
    let mut failures = Vec::new();
    for (local, rows) in [(false, DENSE_ROWS), (true, LOCAL_ROWS)] {
        let (mut store, sheet) = mixed_store(local, rows);
        let mut session = FindSession::default();
        for state in TEXT_STATES {
            build_texts(&mut session, &store, sheet, state);
            failures.extend(check_sequence(
                (&mut store, &mut session),
                sheet,
                &typed,
                &mut |_, _, _| {},
            ));
            failures.extend(check_sequence(
                (&mut store, &mut session),
                sheet,
                &switches,
                &mut |_, _, _| {},
            ));
            failures.extend(check_sequence(
                (&mut store, &mut session),
                sheet,
                &digits,
                &mut |_, _, _| {},
            ));
        }
        // An edit between keystrokes, with the texts warm before it and
        // built again, in part, after it.
        let mut edit = |store: &mut CellStore, session: &mut FindSession, step: usize| {
            edit_at_step_two(store, session, sheet, step);
        };
        for state in TEXT_STATES {
            build_texts(&mut session, &store, sheet, state);
            failures.extend(check_sequence(
                (&mut store, &mut session),
                sheet,
                &typed,
                &mut edit,
            ));
            failures.extend(check_sequence(
                (&mut store, &mut session),
                sheet,
                &digits,
                &mut edit,
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Before the search at index 2, edits a text and a number of `sheet` and
/// builds part of its number texts again.
fn edit_at_step_two(store: &mut CellStore, session: &mut FindSession, sheet: u32, step: usize) {
    if step != 2 {
        return;
    }
    let rows = store.sheets[SheetHandle::from_raw(sheet)].cells.row_count();
    store.set_string(sheet, rows - 1, 0, "apple", 0);
    store.set_number(sheet, 0, 3, 112.5, 0);
    session.build_texts(store, rows + 3);
}

/// A renamed sheet or table changes the text of a formula that names it
/// without changing its value; a narrowed search in formulas finds the new
/// text.
#[test]
fn narrowed_searches_read_renamed_formula_text() {
    let mut failures = Vec::new();
    let mut session = FindSession::default();
    let mut store = CellStore::new();
    let sheet = store.add_sheet(COLUMNS, DENSE_ROWS);
    let data = store.add_sheet(1, 1);
    assert!(
        store.set_sheet_name(data, "data", "Data"),
        "the sheet takes its name"
    );
    store.set_number(data, 0, 0, 1.0, 0);
    let _ = store.set_formula(sheet, 5, 2, "=Data!A1", 0);
    store.recompute(sheet);
    let renamed: [Search; 2] = [("ne", true, false, true), ("new", true, false, true)];
    let mut rename = |store: &mut CellStore, _: &mut FindSession, step: usize| {
        if step == 1 {
            assert!(
                store.rename_sheet(data, "data", "NewData"),
                "the sheet is renamed"
            );
        }
    };
    failures.extend(check_sequence(
        (&mut store, &mut session),
        sheet,
        &renamed,
        &mut rename,
    ));

    // A renamed table changes the text of a formula that names it.
    let table = |store: &mut CellStore, name: &str| {
        let ids = vec!["c1".to_owned()];
        let names = vec!["Amount".to_owned()];
        store.give_ids();
        assert!(
            store.set_table(
                "t1",
                name,
                sheet,
                0,
                0,
                3,
                0,
                true,
                false,
                ids,
                names,
                crate::MadeBy::ThisPerson
            ),
            "the table is set"
        );
    };
    table(&mut store, "Sales");
    let _ = store.set_formula(sheet, 6, 2, "=SUM(Sales[Amount])", 0);
    store.recompute(sheet);
    let retabled: [Search; 2] = [("re", true, false, true), ("reve", true, false, true)];
    let mut rename_table = |store: &mut CellStore, _: &mut FindSession, step: usize| {
        if step == 1 {
            table(store, "Revenue");
        }
    };
    failures.extend(check_sequence(
        (&mut store, &mut session),
        sheet,
        &retabled,
        &mut rename_table,
    ));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn scan_finds_what_the_cell_by_cell_reading_finds() {
    let column_lists: [&[u32]; 3] = [&[0, 1, 2, 3], &[3, 1, 9, 0], &[2, 2, 0]];
    let mut failures = Vec::new();
    let states = [(false, DENSE_ROWS), (true, LOCAL_ROWS)]
        .into_iter()
        .flat_map(|sheet| TEXT_STATES.map(move |state| (sheet, state)));
    for ((local, rows), state) in states {
        let (store, sheet) = mixed_store(local, rows);
        assert_eq!(
            store.sheets[SheetHandle::from_raw(sheet)]
                .cells
                .is_local_paged(),
            local,
            "the sheet's storage"
        );
        let mut session = FindSession::default();
        build_texts(&mut session, &store, sheet, state);
        let settings = [false, true].into_iter().flat_map(|case_insensitive| {
            [false, true].into_iter().flat_map(move |whole_cell| {
                [LookIn::Values, LookIn::Formulas].map(|look_in| FindSettings {
                    case_insensitive,
                    whole_cell,
                    look_in,
                })
            })
        });
        let cases = settings.flat_map(|setting| {
            QUERIES
                .into_iter()
                .flat_map(move |query| column_lists.map(move |columns| (setting, query, columns)))
        });
        for (settings, query, columns) in cases {
            let formulas = settings.look_in == LookIn::Formulas;
            let found = session.search(
                &store,
                sheet,
                columns,
                query,
                settings.case_insensitive,
                settings.whole_cell,
                formulas,
            );
            if found != cell_by_cell(&store, sheet, columns, query, settings) {
                failures.push(format!(
                    "local={local} texts={state:?} {query:?} columns={columns:?} case_insensitive={} whole_cell={} formulas={formulas}",
                    settings.case_insensitive, settings.whole_cell
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A sheet whose column 1 has the format `#,##0.00`, with 1234.5, 7 and
/// 12345 at its top and again at its bottom, past what a part build
/// writes. Column 0 holds 3s, with 7 at row 7, 0.25 in `0.0%` at row 3,
/// -5 in `d-mmm-yy`, a date Excel fills with `#`, at row 4 and 12 in
/// `0 "kg"` at row 5.
fn formatted_store(local: bool, rows: usize) -> (CellStore, u32) {
    let mut store = CellStore::new();
    if local {
        store.set_dense_cells_max(0);
    }
    let sheet = store.add_sheet(2, rows);
    for row in 0..rows {
        store.set_number(sheet, row, 0, 3.0, 0);
    }
    store.set_number(sheet, 7, 0, 7.0, 0);
    store.set_number(sheet, 3, 0, 0.25, 1);
    store.set_number(sheet, 4, 0, -5.0, 2);
    store.set_number(sheet, 5, 0, 12.0, 3);
    for top in [0, rows - 3] {
        for (offset, number) in [1234.5, 7.0, 12_345.0].into_iter().enumerate() {
            store.set_number(sheet, top + offset, 1, number, 0);
        }
    }
    store.recompute(sheet);
    (store, sheet)
}

/// Passes `formatted_store`'s formats for Look in: Formulas or Values, in
/// US English: style 1 `0.0%`, style 2 `d-mmm-yy`, style 3 `0 "kg"`,
/// column 1 `#,##0.00`.
fn pass_formatted_store_formats(session: &mut FindSession, sheet: u32, formulas: bool) {
    let codes = ["0.0%", "d-mmm-yy", "#,##0.00", "0 \"kg\""]
        .map(str::to_owned)
        .to_vec();
    assert!(session.set_formats(
        sheet,
        Vec::new(),
        Vec::new(),
        codes,
        vec![0, 1, 2, 4],
        vec![0, 3],
        vec![0, 0],
        formulas
    ));
}

#[test]
fn scan_compares_a_formatted_number_by_the_text_it_shows() {
    let values = [
        ("1,234", false, vec![0]),
        ("1234", false, vec![]),
        (".00", false, vec![1, 2]),
        ("7.00", true, vec![1]),
        ("25.0%", false, vec![3]),
        ("0.25", false, vec![]),
        ("#", false, vec![4]),
        ("#", true, vec![]),
        ("-5", false, vec![]),
        ("kg", false, vec![5]),
        ("KG", false, vec![]),
        ("2 k", false, vec![5]),
    ];
    let formulas = [
        ("1234", false, vec![0, 2]),
        ("1,234", false, vec![]),
        ("25%", true, vec![3]),
        ("25.0%", false, vec![]),
        ("kg", false, vec![]),
    ];
    let mut failures = Vec::new();
    let sheets = [(false, DENSE_ROWS), (true, LOCAL_ROWS)];
    let looks = [(false, &values[..]), (true, &formulas[..])];
    for ((local, rows), state, (look_in_formulas, cases)) in sheets
        .into_iter()
        .flat_map(|sheet| TEXT_STATES.map(move |state| (sheet, state)))
        .flat_map(|(sheet, state)| looks.map(move |look| (sheet, state, look)))
    {
        let (store, sheet) = formatted_store(local, rows);
        let mut session = FindSession::default();
        pass_formatted_store_formats(&mut session, sheet, look_in_formulas);
        match state {
            Texts::Cold => {}
            Texts::Part => {
                session.start_texts(&store, sheet);
                session.build_texts(&store, rows + rows.div_euclid(2));
            }
            Texts::Warm => {
                session.start_texts(&store, sheet);
                while !session.build_texts(&store, rows) {}
            }
        }
        for (query, whole_cell, top_rows) in cases {
            // Column 1's numbers stand at its top and again at its bottom;
            // column 0's only at the top.
            let expected: Vec<u32> = top_rows
                .iter()
                .map(|&row| (row, u32::from(row <= 2)))
                .chain(
                    top_rows
                        .iter()
                        .filter(|&&row| row <= 2)
                        .map(|&row| (u32_from_usize(rows - 3) + row, 1)),
                )
                .flat_map(<[u32; 2]>::from)
                .collect();
            let found = session.search(
                &store,
                sheet,
                &[0, 1],
                query,
                false,
                *whole_cell,
                look_in_formulas,
            );
            if found != expected {
                failures.push(format!(
                    "local={local} texts={state:?} formulas={look_in_formulas} {query:?} whole_cell={whole_cell}: {found:?}, expected {expected:?}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
