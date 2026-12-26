use crate::calculate::cells::ColumnRows;
use crate::calculate::cells::ColumnValues;
use crate::calculate::criteria::Criterion;
use crate::calculate::range_reader::CellResult;
use crate::calculate::range_reader::LITERAL_COLUMNS_OFF;
use crate::store::CellStore;
use crate::tests::support::shown;
use crate::value::types::FormulaError;
use crate::value::types::Value;

const ROWS: usize = 24;

/// Criteria of every kind the parser produces: comparisons against
/// numbers, text and booleans, blanks, wildcards and numeric text.
const CRITERIA: &[&str] = &[
    "\">5\"",
    "\"<=0\"",
    "\"=\"",
    "\"<>\"",
    "\"\"",
    "\"abc\"",
    "\"ABC\"",
    "\"a*\"",
    "\"<>a*\"",
    "\"?b?\"",
    "\">b\"",
    "\"<B\"",
    "\"TRUE\"",
    "\"<>FALSE\"",
    "\"10\"",
    "\"=10\"",
    "\"<>10\"",
    "\">=2.5\"",
    "\"#REF!\"",
    "5",
    "TRUE",
    "FALSE",
    "Z1",
    "\"~*\"",
    "\" abc \"",
];

/// A sheet whose columns A–E mix numbers, text, booleans, blanks and a
/// non-finite number, which reads as `#NUM!`.
fn mixed_store() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(26, ROWS + 4);
    let texts = [
        "abc", "ABC", "a*", "Abd", "b", "", "10", "xbx", "#REF!", "*", "B",
    ];

    let cells = (0..ROWS).flat_map(|row| (0..5).map(move |column| (row, column)));
    for (row, column) in cells {
        let text = texts[(row + column) % texts.len()];
        match (row * 7 + column * 3) % 6 {
            0 => store.set_number(sheet, row, column, row as f64 - 4.5 + column as f64, 0),
            1 => store.set_string(sheet, row, column, text, 0),
            2 => store.set_bool(sheet, row, column, (row + column) % 2 == 0, 0),
            3 => store.set_number(sheet, row, column, ((row * 3 + column) % 12) as f64, 0),
            4 => {}
            _ => store.set_number(sheet, row, column, 10.0, 0),
        }
    }

    store.set_number(sheet, 3, 1, f64::INFINITY, 0);
    (store, sheet)
}

/// A range argument that is worked out twice doubles the time with every
/// level, so this formula would keep the test busy for minutes.
#[test]
fn a_formula_nested_in_range_arguments_is_worked_out_once() {
    const LEVELS: usize = 20;
    let calls = [
        ("COUNTIF(IF(?>5,A1:A2,B1:B2),1)", "0"),
        ("SUMIFS(IF(?>5,A1:A2,B1:B2),B1:B2,1)", "0"),
        ("COUNTBLANK(IF(?>5,A1:A2,B1:B2))", "2"),
        ("XMATCH(1,IF(?>5,A1:A2,1))", "1"),
        ("EDATE(LAMBDA(x,x)(?),0)", "1"),
    ];
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, calls.len());

    for (row, (call, _)) in calls.iter().enumerate() {
        let formula = (0..LEVELS).fold("1".to_owned(), |inner, _| call.replace('?', &inner));
        store.set_formula(sheet, row, 2, &format!("={formula}"), 0);
    }
    store.recompute(sheet);

    for (row, (_, expected)) in calls.iter().enumerate() {
        assert_eq!(shown(&store, sheet, row, 2), *expected);
    }
}

fn formulas() -> Vec<String> {
    let last = ROWS;
    let mut sources = Vec::new();

    for criterion in CRITERIA {
        sources.push(format!("=COUNTIF(A1:A{last},{criterion})"));
        sources.push(format!("=SUMIF(A1:A{last},{criterion},C1:C{last})"));
        sources.push(format!("=AVERAGEIF(B1:B{last},{criterion},C1:C{last})"));
        sources.push(format!(
            "=COUNTIFS(A1:A{last},{criterion},D1:D{last},\"<>b\")"
        ));
        sources.push(format!(
            "=SUMIFS(C1:C{last},A1:A{last},{criterion},E1:E{last},\">0\")"
        ));
        sources.push(format!("=SUMIFS(B1:B{last},A1:A{last},{criterion})"));
        sources.push(format!("=MAXIFS(E1:E{last},D1:D{last},{criterion})"));
        sources.push(format!(
            "=MINIFS(B1:B{last},A1:A{last},{criterion},C1:C{last},\"<>\")"
        ));
    }

    sources
}

fn results(literal_columns: bool) -> Vec<CellResult> {
    LITERAL_COLUMNS_OFF.with(|off| off.set(!literal_columns));
    let (mut store, sheet) = mixed_store();
    let sources = formulas();

    for (index, source) in sources.iter().enumerate() {
        store.set_formula(sheet, index % ROWS, 6 + index.div_euclid(ROWS), source, 0);
    }
    store.recompute(sheet);
    LITERAL_COLUMNS_OFF.with(|off| off.set(false));

    (0..sources.len())
        .map(|index| {
            CellResult::from(store.get_cell(sheet, index % ROWS, 6 + index.div_euclid(ROWS)))
        })
        .collect()
}

/// Counting and marking a block say of each cell what [`Criterion::matches`]
/// says of its value.
#[test]
fn a_block_is_matched_as_its_values_are() {
    let written = [
        ">5",
        "<=0",
        "=",
        "<>",
        "",
        "abc",
        "<>a*",
        "?b?",
        ">b",
        "TRUE",
        "<>FALSE",
        "10",
        "<>10",
        "0.3",
        "#NUM!",
        "<>#DIV/0!",
    ];
    let numbers = [-1.0, 0.0, 0.1 + 0.2, 0.3, 5.0, 10.0];
    let texts = ["", "abc", "ABC", "xbx", "10", "b"];
    let values: Vec<Value> = numbers
        .map(Value::Number)
        .into_iter()
        .chain(texts.map(Value::text))
        .chain([true, false].map(Value::Bool))
        .chain([FormulaError::Num, FormulaError::DivZero].map(Value::Error))
        .chain([Value::Blank])
        .collect();

    for text in written {
        let criterion = Criterion::parse(Value::text(text)).expect("a criterion");
        // Alone, among numbers only, and all together.
        for block in [&values[..1], &values[..6], &*values] {
            let column: ColumnValues = block.iter().cloned().collect();
            let rows = ColumnRows::Each(column.slice(0, block.len()));
            let expected: Vec<u8> = block
                .iter()
                .map(|value| u8::from(criterion.matches(value)))
                .collect();

            let mut marks = vec![1; block.len()];
            criterion.mark(rows, &mut marks);
            assert_eq!(marks, expected, "{text}");
            let count = expected
                .iter()
                .map(|&mark| usize::from(mark))
                .sum::<usize>();
            assert_eq!(criterion.count(rows, block.len()), count, "{text}");
        }
    }
}

#[test]
fn literal_criteria_match_the_cell_by_cell_walk() {
    let walked = results(false);
    let scanned = results(true);
    for ((source, walked), scanned) in formulas().iter().zip(&walked).zip(&scanned) {
        assert_eq!(walked, scanned, "{source}");
    }
}

/// A sheet of `rows` rows: row numbers in A, text, logical values,
/// blanks and ones in B, and tenths with gaps in C.
fn long_store(rows: usize) -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, rows);
    for row in 0..rows {
        store.set_number(sheet, row, 0, row as f64, 0);
        match row % 5 {
            0 => store.set_string(sheet, row, 1, "abc", 0),
            1 => store.set_string(sheet, row, 1, "b", 0),
            2 => store.set_bool(sheet, row, 1, row % 2 == 0, 0),
            3 => {}
            _ => store.set_number(sheet, row, 1, 1.0, 0),
        }
        if row % 7 != 0 {
            store.set_number(sheet, row, 2, (row % 13) as f64 * 0.1, 0);
        }
    }
    (store, sheet)
}

/// Columns longer than one mask word, where later criteria skip words
/// the first one emptied, give the cell-by-cell walk's results.
#[test]
fn long_columns_match_the_cell_by_cell_walk() {
    const LONG: usize = 300;
    let sources = [
        format!("=COUNTIF(A1:A{LONG},\">=150\")"),
        format!("=COUNTIFS(A1:A{LONG},\"<64\",B1:B{LONG},\"<>b\")"),
        format!("=SUMIFS(C1:C{LONG},A1:A{LONG},\">200\",B1:B{LONG},\"a*\")"),
        format!("=SUMIF(A1:A{LONG},\"<>7\",C1:C{LONG})"),
        format!("=AVERAGEIFS(C1:C{LONG},A1:A{LONG},\">=0\",B1:B{LONG},TRUE)"),
        format!("=MAXIFS(C1:C{LONG},A1:A{LONG},\"<128\")"),
        format!("=MINIFS(C1:C{LONG},B1:B{LONG},\"\")"),
    ];
    let results = |literal_columns: bool| {
        LITERAL_COLUMNS_OFF.with(|off| off.set(!literal_columns));
        let (mut store, sheet) = long_store(LONG);
        for (index, source) in sources.iter().enumerate() {
            store.set_formula(sheet, index, 3, source, 0);
        }
        store.recompute(sheet);
        LITERAL_COLUMNS_OFF.with(|off| off.set(false));
        (0..sources.len())
            .map(|index| {
                let cell = store.get_cell(sheet, index, 3);
                (cell.kind(), cell.num().to_bits(), cell.string())
            })
            .collect::<Vec<_>>()
    };

    let walked = results(false);
    let scanned = results(true);
    for ((source, walked), scanned) in sources.iter().zip(&walked).zip(&scanned) {
        assert_eq!(walked, scanned, "{source}");
    }
}

/// A non-finite number reads as `#NUM!`: it meets an error or `<>`
/// criterion and no numeric comparison, and fails a sum, average or
/// extreme that includes it. Dense and paged storage give the same
/// results. A1:A10 hold 1 to 10 with an infinity in A3 and a negative
/// infinity in A7; B1:B10 hold 1 to 10.
#[test]
fn non_finite_numbers_read_as_errors_in_both_storage_modes() {
    const CASES: &[(&str, &str)] = &[
        ("=COUNTIF(A1:A10,\">0\")", "8"),
        ("=COUNTIF(A1:A10,\">=5\")", "5"),
        ("=COUNTIF(A1:A10,\"<0\")", "0"),
        ("=COUNTIF(A1:A10,\"<>3\")", "10"),
        ("=COUNTIF(A1:A10,\"#NUM!\")", "2"),
        ("=COUNTIFS(A1:A10,\">0\",B1:B10,\">0\")", "8"),
        ("=SUMIF(A1:A10,\">0\")", "45"),
        ("=SUMIF(B1:B10,\">0\",A1:A10)", "#NUM!"),
        ("=SUMIFS(B1:B10,A1:A10,\">0\")", "45"),
        ("=AVERAGEIF(A1:A10,\">0\")", "5.625"),
        ("=AVERAGEIFS(B1:B10,A1:A10,\"<0\")", "#DIV/0!"),
        ("=MAXIFS(A1:A10,B1:B10,\">7\")", "10"),
        ("=MINIFS(A1:A10,B1:B10,\">0\")", "#NUM!"),
    ];

    for paged in [false, true] {
        let mut store = CellStore::new();
        let sheet = if paged {
            let sheet = store.add_paged_sheet(4, 20, 20, 0, 0);
            store.begin_page_load();
            sheet
        } else {
            store.add_sheet(4, 20)
        };
        for row in 0..10 {
            store.set_number(sheet, row, 0, (row + 1) as f64, 0);
            store.set_number(sheet, row, 1, (row + 1) as f64, 0);
        }

        store.set_number(sheet, 2, 0, f64::INFINITY, 0);
        store.set_number(sheet, 6, 0, f64::NEG_INFINITY, 0);
        store.commit_sources();
        for (row, (formula, _)) in CASES.iter().enumerate() {
            store.set_formula(sheet, row, 3, formula, 0);
        }
        store.commit_sources();
        store.recompute(sheet);

        let failures: Vec<String> = CASES
            .iter()
            .enumerate()
            .filter_map(|(row, &(formula, expected))| {
                let actual = shown(&store, sheet, row, 3);
                (actual != expected)
                    .then(|| format!("{formula}: expected {expected}, got {actual}"))
            })
            .collect();
        assert!(
            failures.is_empty(),
            "paged={paged}\n{}",
            failures.join("\n")
        );
    }
}
