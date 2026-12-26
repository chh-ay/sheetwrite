//! Column queries: sort, filter, distinct values, data edges, aggregates and
//! style ids.

use super::*;

#[test]
fn numeric_sort_radix_boundary_matches_comparison_contract() {
    let mut store = CellStore::new();
    let rows = 4_096usize;
    let sheet = store.add_sheet(1, rows);
    let values: Vec<f64> = (0..rows)
        .map(|row| match row % 8 {
            0 => -0.0,
            1 => 0.0,
            2 => f64::MIN_POSITIVE,
            3 => -f64::MIN_POSITIVE,
            4 => f64::MAX,
            5 => -f64::MAX,
            _ => (row as i64 - 2_048) as f64,
        })
        .collect();
    for (row, &value) in values.iter().enumerate() {
        store.set_number(sheet, row, 0, value, 0);
    }

    let mut expected: Vec<u32> = (0..rows as u32).collect();
    expected.sort_unstable_by(|&left, &right| {
        values[left as usize]
            .partial_cmp(&values[right as usize])
            .unwrap()
            .then_with(|| left.cmp(&right))
    });
    assert_eq!(
        store.sort_rows(SheetHandle::from_raw(sheet), 0, true),
        expected
    );

    expected.sort_unstable_by(|&left, &right| {
        values[right as usize]
            .partial_cmp(&values[left as usize])
            .unwrap()
            .then_with(|| left.cmp(&right))
    });
    assert_eq!(
        store.sort_rows(SheetHandle::from_raw(sheet), 0, false),
        expected
    );
}

#[test]
fn data_edge_follows_google_ctrl_arrow_semantics() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 12);
    for row in [0, 1, 2, 6, 7] {
        store.set_string(sheet, row, 0, "x", 0);
    }
    store.set_number(sheet, 1, 2, 1.0, 0);

    assert_eq!(store.data_edge(sheet, 0, 0, 1, 0), 2);
    assert_eq!(store.data_edge(sheet, 7, 0, -1, 0), 6);

    assert_eq!(store.data_edge(sheet, 2, 0, 1, 0), 6);
    assert_eq!(store.data_edge(sheet, 6, 0, -1, 0), 2);

    assert_eq!(store.data_edge(sheet, 4, 0, 1, 0), 6);
    assert_eq!(store.data_edge(sheet, 4, 0, -1, 0), 2);

    assert_eq!(store.data_edge(sheet, 7, 0, 1, 0), 11);
    assert_eq!(store.data_edge(sheet, 0, 0, -1, 0), 0);

    assert_eq!(store.data_edge(sheet, 1, 0, 0, 1), 2);
    assert_eq!(store.data_edge(sheet, 1, 2, 0, 1), 2);

    assert_eq!(store.data_edge(99, 0, 0, 1, 0), 0);
    assert_eq!(store.data_edge(sheet, 50, 0, 1, 0), 0);
}

/// Any app can call `Grid.dataEdge`, so a call without a direction has to end,
/// on a filled cell and on an empty one.
#[test]
fn data_edge_without_a_direction_stays_where_it_is() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 4);
    store.set_string(sheet, 1, 2, "x", 0);

    for row in [1, 3] {
        assert_eq!(store.data_edge(sheet, row, 2, 0, 0), 2, "row {row}");
        assert_eq!(
            store.data_edge_ordered(sheet, &[0, 1, 2, 3], row, 2, 0, 0),
            2,
            "row {row} in a view order"
        );
    }
}

/// A formula is data whatever it returns: Excel's Ctrl+Arrow stops at a
/// formula that shows nothing (`=""`), and the scan in a view order agrees.
#[test]
fn data_edge_stops_at_a_formula_that_shows_nothing_in_any_order() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 4);
    store.set_string(sheet, 0, 1, "x", 0);
    store.set_formula(sheet, 1, 1, "=\"\"", 0);
    store.set_string(sheet, 3, 1, "x", 0);
    store.recompute(sheet);

    let view_order: Vec<u32> = (0..4).collect();
    assert_eq!(store.data_edge(sheet, 0, 1, 1, 0), 1, "in data order");
    assert_eq!(
        store.data_edge_ordered(sheet, &view_order, 0, 1, 1, 0),
        1,
        "in a view order"
    );
}

/// A query, what it returned, and what it should return.
type QueryCase<'a> = (&'a str, Vec<u32>, &'a [u32]);

/// A formula that reads an empty cell holds 0, as in Excel, so every query
/// reads the 0 the cell shows: text queries find it, and the Empty filter
/// does not keep it. Each row is a query and the rows or cells it returns.
#[test]
fn a_formula_that_reads_an_empty_cell_queries_as_0() {
    const CONTAINS: u8 = 1;
    const EMPTY: u8 = 3;
    const NON_EMPTY: u8 = 4;

    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 1);
    store.set_formula(sheet, 0, 0, "=C1", 0);
    store.recompute(sheet);
    let filter = |kind: u8, texts: &[&str]| {
        let owned_texts = texts.iter().map(|&text| text.to_owned()).collect();
        store.filter_rows_multi(sheet, &[0], &[kind], &[0], &[], &[], &[], &[], owned_texts)
    };

    let cases: [QueryCase<'_>; 7] = [
        ("Contains filter", filter(CONTAINS, &["0"]), &[0]),
        ("text filter", store.filter_rows(sheet, 0, "0"), &[0]),
        ("Empty filter", filter(EMPTY, &[]), &[]),
        ("NonEmpty filter", filter(NON_EMPTY, &[]), &[0]),
        (
            "Find in part of a cell",
            FindSession::default().search(&store, sheet, &[0], "0", true, false, false),
            &[0, 0],
        ),
        (
            "Find the whole cell",
            FindSession::default().search(&store, sheet, &[0], "0", true, true, false),
            &[0, 0],
        ),
        (
            "wildcard Find",
            FindSession::default().search(&store, sheet, &[0], "0*", true, true, false),
            &[0, 0],
        ),
    ];
    for (query, found, expected) in cases {
        assert_eq!(found, expected, "{query}");
    }
}

#[test]
fn mixed_formula_queries_order_errors_text_booleans_and_empty_aggregates() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 6);
    store.set_formula(sheet, 0, 0, "=1/0", 0);
    store.set_formula(sheet, 1, 0, "=\"beta\"", 0);
    store.set_formula(sheet, 2, 0, "=TRUE", 0);
    store.set_string(sheet, 3, 0, "alpha", 0);
    store.set_number(sheet, 4, 0, 7.0, 0);

    store.set_formula(sheet, 0, 1, "=1/0", 0);
    store.set_formula(sheet, 1, 1, "=2+3", 0);
    store.set_number(sheet, 2, 1, 7.0, 0);
    store.recompute(sheet);

    assert_eq!(
        store.sort_rows(SheetHandle::from_raw(sheet), 0, true),
        vec![4, 3, 1, 2, 0, 5]
    );
    assert_eq!(
        store.sort_rows(SheetHandle::from_raw(sheet), 0, false),
        vec![0, 2, 1, 3, 4, 5]
    );
    assert_close(store.aggregate(sheet, 1, 0), 12.0);
    assert_close(store.aggregate(sheet, 1, 1), 6.0);
    assert_close(store.aggregate(sheet, 1, 2), 5.0);
    assert_eq!(
        FindSession::default().search(&store, sheet, &[0], "#DIV/0!", false, true, false),
        vec![0, 0]
    );
    assert_eq!(
        FindSession::default().search(&store, sheet, &[0], "beta", false, true, false),
        vec![1, 0]
    );
    assert!(FindSession::default()
        .search(&store, sheet, &[u32::MAX], "x", true, false, false)
        .is_empty());
    assert!(FindSession::default()
        .search(&store, sheet, &[0], "", true, false, false)
        .is_empty());
    assert_close(store.aggregate(sheet, 1, 3), 7.0);
    assert_close(store.aggregate(sheet, 1, 4), 2.0);

    let general_sum = store.aggregate(sheet, 1, 1) * store.aggregate(sheet, 1, 4);
    assert_close(store.aggregate(sheet, 1, 0), general_sum);

    for op in 0..=4 {
        assert_close(store.aggregate(sheet, 2, op), 0.0);
    }
}

#[test]
fn find_takes_excel_wildcards_and_looks_in_formulas() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(1, 4);
    store.set_string(sheet, 0, 0, "apple", 0);
    store.set_string(sheet, 1, 0, "Apple pie", 0);
    store.set_formula(sheet, 2, 0, "=A1&\"*\"", 0);
    store.set_string(sheet, 3, 0, "a*e", 0);
    store.recompute(sheet);
    let find = |query: &str, case_insensitive: bool, whole_cell: bool, formulas: bool| {
        FindSession::default().search(
            &store,
            sheet,
            &[0],
            query,
            case_insensitive,
            whole_cell,
            formulas,
        )
    };

    // `*` stands for any run of characters, anywhere in the cell's text.
    assert_eq!(
        find("A*e", true, false, false),
        vec![0, 0, 1, 0, 2, 0, 3, 0]
    );
    // Looking in formulas, A3 shows its formula, `=A1&"*"`, which has no `e`.
    assert_eq!(find("A*e", true, false, true), vec![0, 0, 1, 0, 3, 0]);
    // `?` stands for one character; the whole cell must match.
    assert_eq!(find("a?ple", true, true, true), vec![0, 0]);
    // `~` makes the next `*` literal.
    assert_eq!(find("a~*e", true, false, true), vec![3, 0]);
    // A reference in a formula is found in formulas, not in values.
    assert_eq!(find("A1", true, false, true), vec![2, 0]);
    assert!(find("A1", true, false, false).is_empty());
    // Match case compares a pattern's letters as written.
    assert_eq!(find("A*e", false, false, false), vec![1, 0]);
}

#[test]
fn range_style_remap_bounds_output_by_distinct_ids_and_rejects_invalid_tables() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 4);
    for row in 0..4 {
        store.set_number(sheet, row, 0, row as f64, 4);
        store.set_number(sheet, row, 1, row as f64, if row % 2 == 0 { 7 } else { 4 });
        store.set_number(sheet, row, 2, row as f64, 7);
    }

    assert_eq!(store.range_style_ids(sheet, 0, 0, 3, 2), vec![4, 7]);
    assert!(store.remap_range_styles(sheet, 0, 0, 3, 2, &[4, 7], &[40, 70]));
    assert_eq!(store.range_style_ids(sheet, 0, 0, 3, 2), vec![40, 70]);
    assert!(store.remap_range_styles(sheet, 0, 0, 3, 2, &[40, 70], &[0, 0]));
    assert_eq!(store.range_style_ids(sheet, 0, 0, 3, 2), vec![0]);

    assert!(store.range_style_ids(sheet, 2, 0, 1, 2).is_empty());
    assert!(store.range_style_ids(sheet + 1, 0, 0, 0, 0).is_empty());
    assert!(!store.remap_range_styles(sheet, 2, 0, 1, 2, &[0], &[1]));
    assert!(!store.remap_range_styles(sheet, 0, 0, 3, 2, &[0], &[]));
    assert!(!store.remap_range_styles(sheet, 0, 0, 4, 2, &[0], &[1]));
}

#[test]
fn multi_filter_kinds_match_resolved_cell_values() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(1, 6);
    store.set_number(sheet, 0, 0, 1.0, 0);
    store.set_number(sheet, 1, 0, 2.0, 0);
    store.set_string(sheet, 2, 0, "Alpha", 0);
    store.set_bool(sheet, 3, 0, true, 0);
    store.set_formula(sheet, 5, 0, "=1/0", 0);
    store.recompute(sheet);

    assert_eq!(
        store.filter_rows_multi(
            sheet,
            &[0],
            &[0],
            &[0],
            &[],
            &[0],
            &[1],
            &[],
            vec!["Alpha".to_owned()],
        ),
        vec![2]
    );
    assert_eq!(
        store.filter_rows_multi(sheet, &[0], &[0], &[1], &[], &[0], &[0], &[], vec![]),
        vec![4]
    );
    assert_eq!(
        store.filter_rows_multi(
            sheet,
            &[0],
            &[1],
            &[0],
            &[],
            &[0],
            &[1],
            &[],
            vec!["div/0".to_owned()],
        ),
        vec![5]
    );

    assert_eq!(
        store.filter_rows_multi(sheet, &[0], &[3], &[], &[], &[], &[], &[], vec![]),
        vec![4]
    );
    assert_eq!(
        store.filter_rows_multi(sheet, &[0], &[4], &[], &[], &[], &[], &[], vec![]),
        vec![0, 1, 2, 3, 5]
    );
    assert!(store
        .filter_rows_multi(sheet, &[0], &[99], &[], &[], &[], &[], &[], vec![])
        .is_empty());

    let mut limited = store.distinct_values(sheet, 0, 2);
    assert_eq!(limited.take_kinds().len(), 2);
    assert_eq!(
        store.sort_rows_multi(sheet, &[0], &[], &[u32::MAX, 1, 0], &[], Vec::new()),
        vec![0, 1]
    );
    assert_eq!(store.data_edge_ordered(sheet, &[0, 1], 0, 0, 0, 1), 0);
}

/// A COUNTIF criterion and the rows a custom filter with it keeps.
type CriterionCase = (&'static str, &'static [u32]);

/// Unlike in COUNTIF, `=` compares the text a cell shows.
#[test]
fn custom_filters_match_as_countif_criteria() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(1, 14);
    store.set_number(sheet, 0, 0, 5.0, 0);
    store.set_number(sheet, 1, 0, 10.0, 0);
    store.set_string(sheet, 2, 0, "apple", 0);
    store.set_string(sheet, 3, 0, "Apricot", 0);
    store.set_string(sheet, 4, 0, "banana", 0);
    // Row 5 stays blank.
    store.set_bool(sheet, 6, 0, true, 0);
    store.set_string(sheet, 7, 0, "a*b", 0);
    store.set_string(sheet, 8, 0, "grape", 0);
    store.set_formula(sheet, 9, 0, "=1/0", 0);
    store.set_string(sheet, 10, 0, "5", 0);
    store.set_string(sheet, 11, 0, "5.0", 0);
    store.set_string(sheet, 12, 0, "TRUE", 0);
    store.set_string(sheet, 13, 0, "", 0);
    store.recompute(sheet);

    let custom = |criteria: &[&str], any: bool| {
        store.filter_rows_multi(
            sheet,
            &[0],
            &[5],
            &[u8::from(any)],
            &[],
            &[0],
            &[criteria.len() as u32],
            &[],
            criteria.iter().map(|text| (*text).to_owned()).collect(),
        )
    };

    let table: &[CriterionCase] = &[
        ("=5", &[0, 10]),
        (">5", &[1]),
        (">=5", &[0, 1]),
        ("<10", &[0]),
        ("<=10", &[0, 1]),
        // Does not equal keeps every other cell, blanks and errors included.
        ("<>5", &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]),
        // Text compares without case.
        ("=APPLE", &[2]),
        (">b", &[4, 8, 12]),
        // Begins with, ends with, contains and does not contain are wildcards.
        ("=a*", &[2, 3, 7]),
        ("=*na", &[4]),
        ("=*an*", &[4]),
        ("<>*an*", &[0, 1, 2, 3, 5, 6, 7, 8, 9, 10, 11, 12, 13]),
        ("=?pple", &[2]),
        // `~` escapes a wildcard.
        ("=a~*b", &[7]),
        ("=", &[5, 13]),
        ("<>", &[0, 1, 2, 3, 4, 6, 7, 8, 9, 10, 11, 12]),
        ("=TRUE", &[6, 12]),
        ("=#DIV/0!", &[9]),
    ];
    for (criterion, expected) in table {
        assert_eq!(
            custom(&[criterion], false),
            expected.to_vec(),
            "{criterion}"
        );
    }

    assert_eq!(custom(&[">=5", "<10"], false), vec![0]);
    assert_eq!(custom(&[">=10", "=apple"], true), vec![1, 2]);
}

/// Column 0 of 16 rows covering every kind the distinct scan distinguishes:
/// numbers (`-0.0`, `0.0` and NaN included), pooled text with repeats, a blank,
/// booleans, an error formula whose text carries no pool id, and a text formula
/// whose result equals a stored string.
fn fill_mixed_distinct_column(store: &mut CellStore, sheet: u32) {
    store.set_string(sheet, 0, 0, "Beta", 0);
    store.set_number(sheet, 1, 0, 2.0, 0);
    store.set_string(sheet, 2, 0, "Beta", 0);
    store.set_formula(sheet, 3, 0, "=1/0", 0);
    store.set_number(sheet, 4, 0, 2.0, 0);
    store.set_bool(sheet, 5, 0, true, 0);
    store.set_number(sheet, 6, 0, -0.0, 0);
    store.set_number(sheet, 7, 0, 0.0, 0);
    store.set_number(sheet, 8, 0, f64::NAN, 0);
    store.set_number(sheet, 9, 0, f64::NAN, 0);
    store.set_string(sheet, 11, 0, "Alpha", 0);
    store.set_formula(sheet, 12, 0, "=\"Alpha\"", 0);
    store.set_string(sheet, 13, 0, "Beta", 0);
    store.set_bool(sheet, 14, 0, false, 0);
    store.set_formula(sheet, 15, 0, "=1+0", 0);
    store.recompute(sheet);
}

fn distinct_number_bits(column: &mut DistinctColumn) -> Vec<u64> {
    column
        .take_numbers()
        .into_iter()
        .map(f64::to_bits)
        .collect()
}

#[test]
fn distinct_values_limit_stops_the_first_seen_scan() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(1, 16);
    fill_mixed_distinct_column(&mut store, sheet);

    // The error formula at row 3 has no pool id, so the scan restarts with
    // content hashing; a limit past that row still lists first-seen values.
    let mut three = store.distinct_values(sheet, 0, 3);
    assert_eq!(three.take_kinds(), vec![2, 1, 2]);
    assert_eq!(distinct_number_bits(&mut three), vec![2.0f64.to_bits()]);
    assert_eq!(three.take_texts(), vec!["Beta", "#DIV/0!"]);

    let mut eight = store.distinct_values(sheet, 0, 8);
    assert_eq!(eight.take_kinds(), vec![2, 1, 2, 3, 1, 1, 1, 0]);
    assert_eq!(
        distinct_number_bits(&mut eight),
        vec![
            2.0f64.to_bits(),
            1.0f64.to_bits(),
            (-0.0f64).to_bits(),
            0.0f64.to_bits(),
            f64::NAN.to_bits(),
        ]
    );
    assert_eq!(eight.take_texts(), vec!["Beta", "#DIV/0!"]);

    let mut all = store.distinct_values(sheet, 0, 64);
    assert_eq!(all.take_kinds().len(), 11);
    assert_eq!(all.take_texts(), vec!["Beta", "#DIV/0!", "Alpha"]);
}

#[test]
fn distinct_texts_come_joined_with_their_utf16_lengths() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(1, 4);
    for (row, text) in ["Oslo", "Zürich", "😀 Lima", "Oslo"]
        .into_iter()
        .enumerate()
    {
        store.set_string(sheet, row, 0, text, 0);
    }
    store.recompute(sheet);

    // "ü" is one UTF-16 unit and two UTF-8 bytes; "😀" is two units and four bytes.
    let mut joined = store.distinct_values(sheet, 0, 0);
    assert_eq!(joined.take_text_joined(), "OsloZürich😀 Lima");
    assert_eq!(joined.take_text_lengths(), vec![4, 6, 7]);
    let mut split = store.distinct_values(sheet, 0, 0);
    assert_eq!(split.take_texts(), vec!["Oslo", "Zürich", "😀 Lima"]);
}

#[test]
fn distinct_values_in_rows_reads_only_the_row_range_or_the_listed_rows() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(1, 16);
    fill_mixed_distinct_column(&mut store, sheet);

    // Rows 11..14 hold "Alpha", a formula that evaluates to "Alpha", and "Beta".
    let mut middle = store.distinct_values_in_rows(sheet, 0, 11, 14, 0, None, true);
    assert_eq!(middle.take_kinds(), vec![2, 2]);
    assert_eq!(middle.take_texts(), vec!["Alpha", "Beta"]);
    assert_eq!(middle.take_counts(), vec![2, 1]);

    // A range past the last row is clipped to the sheet.
    let mut tail = store.distinct_values_in_rows(sheet, 0, 14, 100, 0, None, false);
    assert_eq!(tail.take_kinds(), vec![3, 1]);
    assert_eq!(
        distinct_number_bits(&mut tail),
        vec![0.0f64.to_bits(), 1.0f64.to_bits()]
    );

    // Listed rows are read in their order; row 15 lies past the range and
    // row 40 past the sheet, so both are skipped.
    let rows = vec![13, 15, 11, 40];
    let mut listed = store.distinct_values_in_rows(sheet, 0, 11, 14, 0, Some(rows), false);
    assert_eq!(listed.take_kinds(), vec![2, 2]);
    assert_eq!(listed.take_texts(), vec!["Beta", "Alpha"]);

    // An empty list keeps no rows, unlike no list.
    let mut none = store.distinct_values_in_rows(sheet, 0, 0, 16, 0, Some(Vec::new()), false);
    assert!(none.take_kinds().is_empty());
}

#[test]
fn match_cache_handles_repeats_eviction_and_collisions() {
    let mut store = CellStore::new();
    // More distinct values than MATCH_CACHE_SLOTS (1024) so str_ids collide
    // mod slot count and evict each other mid-scan.
    let rows = 3000usize;
    let sheet = store.add_sheet(2, rows);
    for row in 0..rows {
        store.set_string(sheet, row, 0, &format!("item{row}"), 0);
        store.set_string(
            sheet,
            row,
            1,
            if row % 3 == 0 { "Tokyo" } else { "Berlin" },
            0,
        );
    }

    // Unique column: a colliding/evicting cache must still equal a brute scan.
    let expected: Vec<u32> = (0..rows)
        .filter(|row| format!("item{row}").contains('7'))
        .map(|row| row as u32)
        .collect();
    assert_eq!(store.filter_rows(sheet, 0, "7"), expected);

    let tokyo: Vec<u32> = (0..rows).step_by(3).map(|row| row as u32).collect();
    assert_eq!(store.filter_rows(sheet, 1, "tokyo"), tokyo);
}

/// "Values" filter coverage: the per-column lookup must keep the same rows as
/// the linear scan, including NaN, `-0.0`, blanks, booleans and text.
mod value_set_filter {
    use crate::*;

    /// [`crate::find_and_sort::VALUE_SET_TRUE`]: the view layer's picked `TRUE`.
    const PICKED_TRUE: &str = "\0TRUE";
    /// [`crate::find_and_sort::VALUE_SET_FALSE`]: the view layer's picked `FALSE`.
    const PICKED_FALSE: &str = "\0FALSE";

    /// One column of 15 rows covering every kind the filter distinguishes:
    /// numbers (`-0.0` and NaN included), pooled text, a text cell that spells a
    /// boolean, real booleans, a blank, an error formula and a text formula.
    fn mixed_column_store() -> (CellStore, u32) {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(1, 15);
        store.set_number(sheet, 0, 0, 1.0, 0);
        store.set_number(sheet, 1, 0, -0.0, 0);
        store.set_number(sheet, 2, 0, 0.0, 0);
        store.set_number(sheet, 3, 0, f64::NAN, 0);
        store.set_number(sheet, 4, 0, 2.0, 0);
        store.set_string(sheet, 5, 0, "Alpha", 0);
        store.set_string(sheet, 6, 0, "Beta", 0);
        store.set_string(sheet, 7, 0, "TRUE", 0);
        store.set_bool(sheet, 8, 0, true, 0);
        store.set_bool(sheet, 9, 0, false, 0);
        // Row 10 stays blank.
        store.set_formula(sheet, 11, 0, "=1/0", 0);
        store.set_formula(sheet, 12, 0, "=\"Alpha\"", 0);
        store.set_number(sheet, 13, 0, 3.0, 0);
        store.set_number(sheet, 14, 0, 7.0, 0);
        store.recompute(sheet);
        (store, sheet)
    }

    /// Runs a "values" filter over column 0. Up to
    /// [`crate::find_and_sort::VALUE_SET_LINEAR_MAX`] picks take the linear scan; more take the lookup.
    fn filter_values(
        store: &CellStore,
        sheet: u32,
        numbers: &[f64],
        texts: &[&str],
        include_blank: bool,
    ) -> Vec<u32> {
        store.filter_rows_multi(
            sheet,
            &[0],
            &[0],
            &[u8::from(include_blank)],
            &[],
            &[numbers.len() as u32],
            &[texts.len() as u32],
            numbers,
            texts.iter().map(|text| (*text).to_owned()).collect(),
        )
    }

    #[test]
    fn value_lookup_matches_the_linear_scan_for_numbers_with_nan_and_negative_zero() {
        let (store, sheet) = mixed_column_store();
        let long = [1.0, 0.0, -0.0, f64::NAN, 2.0, 3.0, 4.0, 5.0, 5.0];
        let short = [1.0, 0.0, -0.0, f64::NAN, 2.0, 3.0, 4.0, 5.0];
        // NaN is never equal to anything, and `-0.0` equals `0.0`; the NaN cell
        // in row 3 and the unpicked 7.0 in row 14 stay out either way.
        let expected = vec![0, 1, 2, 4, 13];
        assert_eq!(filter_values(&store, sheet, &long, &[], false), expected);
        assert_eq!(filter_values(&store, sheet, &short, &[], false), expected);
    }

    #[test]
    fn boolean_picks_match_boolean_cells_only() {
        let (store, sheet) = mixed_column_store();
        let picks = [PICKED_TRUE, PICKED_FALSE, "a", "b", "c", "d", "e", "f", "g"];
        // The text cell in row 7 spells TRUE but is not a boolean.
        assert_eq!(filter_values(&store, sheet, &[], &picks, false), vec![8, 9]);
        assert_eq!(
            filter_values(&store, sheet, &[], &picks[..1], false),
            vec![8]
        );
    }
}

/// The dense column scans in `filterRows` and `dataEdgeOrdered` classify
/// literals from the raw kind byte. These tests put formula results and
/// calculated spill cells in the same column, so the branches that resolve a
/// calculated slot are covered too.
mod dense_reader_fast_paths {
    use super::*;

    const ROWS: usize = 14;
    const SPILL_ANCHOR_ROW: usize = 7;
    const SPILL_CHILD_ROWS: [usize; 2] = [8, 9];

    /// Column A: a literal of each kind, formulas with number, text, error
    /// and boolean results, and `=SEQUENCE(3)`, whose rows 8 and 9 are
    /// calculated cells with no source. Every written cell has its own style.
    fn formula_column() -> (CellStore, u32) {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(2, ROWS);
        store.set_number(sheet, 0, 0, 5.0, 1);
        store.set_string(sheet, 1, 0, "Needle 7", 2);
        store.set_bool(sheet, 2, 0, true, 3);
        store.set_formula(sheet, 4, 0, "=2+3", 4);
        store.set_formula(sheet, 5, 0, "=\"needle\"", 5);
        store.set_formula(sheet, 6, 0, "=1/0", 6);
        store.set_formula(sheet, SPILL_ANCHOR_ROW, 0, "=SEQUENCE(3)", 7);
        store.set_formula(sheet, 10, 0, "=12345", 8);
        store.set_formula(sheet, 11, 0, "=TRUE", 9);
        store.recompute(sheet);

        for (row, value) in SPILL_CHILD_ROWS.into_iter().zip([2.0, 3.0]) {
            assert_close(store.get_cell(sheet, row, 0).num(), value);
        }
        (store, sheet)
    }

    #[test]
    fn filter_rows_matches_formula_results_and_spilled_values() {
        let (store, sheet) = formula_column();
        let cases: [CriterionCase; 6] = [
            ("needle", &[1, 5]),
            ("5", &[0, 4, 10]),
            ("2", &[8, 10]),
            ("3", &[9, 10]),
            ("true", &[2, 11]),
            ("#div/0", &[6]),
        ];
        for (needle, rows) in cases {
            assert_eq!(
                store.filter_rows(sheet, 0, needle),
                rows,
                "needle {needle:?}"
            );
        }
    }

    #[test]
    fn data_edge_ordered_treats_formula_and_spilled_cells_as_data() {
        let (store, sheet) = formula_column();
        // View order puts blank row 3 first and blank row 12 after the literals.
        let order: Vec<u32> = [3, 0, 1, 2, 12, 4, 5, 6, 7, 8, 9, 10, 11, 13]
            .into_iter()
            .collect();
        let last_view = (order.len() - 1) as u32;
        let cases = [
            (0, 1, 1),
            (1, 1, 3),
            (3, 1, 5),
            (5, 1, 12),
            (12, 1, last_view),
            (12, -1, 5),
            (5, -1, 3),
        ];
        for (view, step, expected) in cases {
            assert_eq!(
                store.data_edge_ordered(sheet, &order, view, 0, step, 0),
                expected,
                "from view {view} by {step}"
            );
        }
    }
}
