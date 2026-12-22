//! Formula regressions end to end: named ranges, evaluation limits, LET and
//! array operators.

use super::*;

#[test]
fn named_ranges_resolve_scope_rebase_delete_cycle_and_preserve_unknown_sources() {
    let mut store = CellStore::new();

    let data = store.add_sheet(2, 4);
    let summary = store.add_sheet(4, 2);
    let other = store.add_sheet(1, 1);
    store.set_sheet_name(data, "data", "Data");
    store.set_sheet_name(summary, "summary", "Summary");
    store.set_sheet_name(other, "other", "Other");
    for (row, value) in [1.0, 2.0, 3.0].into_iter().enumerate() {
        store.set_number(data, row, 0, value, 0);
        store.set_number(data, row, 1, value * 10.0, 0);
    }
    store.set_formula(summary, 0, 0, "=SUM(Values)", 0);
    store.set_formula(other, 0, 0, "=SUM(Values)", 0);
    assert!(store.set_named_range("Values", -1, data, 0, 0, 2, 0));
    assert!(store.set_named_range("Values", summary as i32, data, 0, 1, 2, 1));
    assert_close(number(&store, summary, 0, 0), 60.0);
    assert_close(number(&store, other, 0, 0), 6.0);

    assert!(store.set_named_range("Self", summary as i32, summary, 0, 1, 0, 1));
    store.set_formula(summary, 0, 1, "=SUM(Self)", 0);
    store.set_formula(summary, 0, 2, "=UNSUPPORTED(A1)", 0);
    store.recompute(summary);
    assert_close(number(&store, summary, 0, 1), 0.0);
    assert_eq!(string(&store, summary, 0, 2).as_deref(), Some("#NAME?"));
    assert_eq!(
        store.formula_source(summary, 0, 2).as_deref(),
        Some("=UNSUPPORTED(A1)")
    );

    store.add_rows(data, 1, 1);
    store.recompute(other);
    assert_close(number(&store, other, 0, 0), 6.0);
    // The name stays without its cells, as in Excel.
    store.remove_rows(data, 0, 4);
    store.recompute(other);
    assert_eq!(string(&store, other, 0, 0).as_deref(), Some("#REF!"));
}

#[test]
fn whole_sheet_aggregates_read_every_row_and_only_copied_ranges_return_num() {
    let rows = calc::SHEET_ROWS as usize;
    let mut store = CellStore::new();
    let sheet = store.add_sheet(7, rows);
    store.set_number(sheet, 0, 0, 1.0, 0);
    store.set_number(sheet, rows - 1, 0, 2.0, 0);
    store.set_string(sheet, 0, 1, "x", 0);
    store.set_number(sheet, 4, 4, 3.0, 0);
    // A:E on a full-height sheet is 5,242,880 cells. Excel has no range-size
    // error; only a function that copies its values (MEDIAN) is bounded. One
    // row per read path: the range fold (SUM, COUNT, AVERAGE, MIN, MAX),
    // criteria with and without a value range, and SUMPRODUCT.
    assert_formulas(
        &mut store,
        sheet,
        6,
        &[
            ("=SUM(A:E,1)", "7"),
            ("=COUNTIF(A:E,\">0\")", "3"),
            ("=AVERAGEIFS(A:E,A:E,\">1\")", "2.5"),
            ("=SUMPRODUCT(A:E)", "6"),
            ("=MEDIAN(A:E)", "#NUM!"),
        ],
    );
}

#[test]
fn deep_formula_evaluation_returns_num_error() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(2, FORMULA_RECURSION_LIMIT + 5);
    store.set_number(sheet, 0, 0, 1.0, 0);
    for row in 1..FORMULA_RECURSION_LIMIT + 4 {
        let src = format!("=A{row}+1");
        store.set_formula(sheet, row, 0, &src, 0);
    }
    store.recompute(sheet);

    assert_eq!(
        string(&store, sheet, FORMULA_RECURSION_LIMIT + 3, 0).as_deref(),
        Some("#NUM!")
    );
}

/// Control, lookup, reference and aggregate formulas end to end, with the
/// edge rules the conformance corpus does not reach: the formula's own
/// position, LET scopes and unused bindings, lazy CHOOSE, shape mismatches,
/// an empty argument, XMATCH's search and wildcard modes, and error
/// constants written in a formula.
#[test]
fn formula_edge_rules_give_the_excel_result() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(6, 32);
    for (row, (left, right)) in [(1.0, 10.0), (2.0, 20.0), (3.0, 30.0)]
        .into_iter()
        .enumerate()
    {
        store.set_number(sheet, row, 0, left, 0);
        store.set_number(sheet, row, 1, right, 0);
    }
    for (row, text) in ["alpha", "a*", ">abc"].into_iter().enumerate() {
        store.set_string(sheet, row, 2, text, 0);
    }
    let cases = [
        ("=ROW()*100+COLUMN()", "104"),
        ("=ADDRESS(3,4)", "$D$3"),
        ("=COUNTBLANK(E1:E3)", "3"),
        ("=SUBTOTAL(9,A1:A3)", "6"),
        ("=SUMPRODUCT(A1:A3,B1:B3)", "140"),
        ("=MAXIFS(B1:B3,A1:A3,\">1\")", "30"),
        ("=MINIFS(B1:B3,A1:A3,\">1\")", "20"),
        ("=XMATCH(2,A1:A3,0)", "2"),
        ("=XMATCH(2,{1;2;2},0,-1)", "3"),
        ("=XMATCH(\"a*\",C1:C3,2)", "1"),
        ("=LET(x,2,LET(x,3,x)+x)", "5"),
        ("=SUM(LET(x,SEQUENCE(2),1),2)", "3"),
        ("=LET(x,1/0,7)", "7"),
        ("=CHOOSE(2,1/0,7)", "7"),
        ("=ROWS(CHOOSE(1,A1:B2))", "2"),
        ("=COLUMNS(CHOOSE(1,A1:B2))", "2"),
        ("=MAXIFS(A1:B1,A1:A2,\">0\")", "#VALUE!"),
        ("=MAXIFS(CHOOSE(1,B1:B3),CHOOSE(1,A1:A3),\">1\")", "30"),
        ("=MAXIFS(CHOOSE(1,B1:B3),CHOOSE(1,A1:B2),\">1\")", "#VALUE!"),
        ("=SUMPRODUCT(A1:B1,A1:A2)", "#VALUE!"),
        ("=LOG(100,)", "2"),
        ("=XMATCH(2.5,A1:A3,-1)", "2"),
        ("=XMATCH(\"a~*\",C1:C3,2)", "2"),
        ("=XMATCH(\">*\",C1:C3,2)", "3"),
        ("=#N/A", "#N/A"),
        ("=IF(A1>1,1,#DIV/0!)", "#DIV/0!"),
        ("=IFERROR(#NUM!,7)", "7"),
        ("=IFERROR(Gone!#REF!,8)", "8"),
        ("=LET(x,A1,x+1)", "2"),
    ];
    for (row, (source, _)) in cases.iter().enumerate() {
        store.set_formula(sheet, row, 3, source, 0);
    }
    store.recompute(sheet);
    for (row, (source, expected)) in cases.iter().enumerate() {
        let shown = string(&store, sheet, row, 3)
            .unwrap_or_else(|| number(&store, sheet, row, 3).to_string());
        assert_eq!(shown, *expected, "{source}");
    }

    store.set_number(sheet, 0, 0, 5.0, 0);
    store.recompute(sheet);
    assert_close(number(&store, sheet, cases.len() - 1, 3), 6.0);
}

/// A formula that names a missing sheet shows its result, also to a formula that
/// is entered later, when the first is not calculated again.
#[test]
fn a_formula_that_names_a_missing_sheet_reads_as_its_result() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 4);
    store.set_sheet_name(sheet, "sheet", "Sheet1");
    store.set_formula(sheet, 0, 0, "=IFERROR(Data!A1,5)", 0);
    store.set_formula(sheet, 1, 0, "=IFERROR(Data!A1,\"none\")", 0);
    store.set_formula(sheet, 2, 0, "=Data!A1", 0);
    store.commit_sources();
    store.set_formula(sheet, 0, 1, "=A1+1", 0);
    store.commit_sources();

    let column: Vec<String> = (0..3).map(|row| shown(&store, sheet, row, 0)).collect();
    assert_eq!(column, ["5", "none", "#REF!"]);
    assert_eq!(shown(&store, sheet, 0, 1), "6");
}

#[test]
fn let_takes_126_names_and_long_chains_of_them() {
    fn bindings(count: usize) -> String {
        let mut source = String::from("=LET(");
        for index in 0..count {
            source.push_str(&format!("name_{index},{index},"));
        }
        source.push_str(&format!("name_{}", count - 1));
        source.push(')');
        source
    }

    fn doubling(depth: usize) -> String {
        let mut source = String::from("=LET(value_0,1");
        for index in 1..=depth {
            source.push_str(&format!(
                ",value_{index},value_{}+value_{}",
                index - 1,
                index - 1
            ));
        }
        source.push_str(&format!(",value_{depth})"));
        source
    }

    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 4);
    store.set_formula(sheet, 0, 0, &bindings(126), 0);
    store.set_formula(sheet, 0, 1, &bindings(127), 0);
    store.set_formula(sheet, 0, 2, &doubling(39), 0);
    store.recompute(sheet);

    assert_close(number(&store, sheet, 0, 0), 125.0);
    assert_eq!(string(&store, sheet, 0, 1).as_deref(), Some("#VALUE!"));
    assert_close(number(&store, sheet, 0, 2), 549_755_813_888.0);
}

/// Excel's results. `[1]` stands for sixteen steps from 1 that each double the
/// one before, which are too long to write out as one expression.
#[test]
fn a_long_let_calculates_each_name_once() {
    const CASES: [(&str, f64); 9] = [
        ("=LET([RAND()],value_16-65536*value_0)", 0.0),
        ("=SUM(LET([RANDARRAY(2)],value_16-65536*value_0))", 0.0),
        (
            "=LET(drawn,RAND(),[drawn+0],scaled,LAMBDA(x,x*drawn),value_16-65536*scaled(1))",
            0.0,
        ),
        ("=LET(outer,LET([3],value_16),outer+1)", 196_609.0),
        (
            "=LET(factor,2,outer,LET(factor,3,[3*factor],value_16),outer+factor)",
            589_826.0,
        ),
        (
            "=LET([1],cell,INDEX(B1:C3,2,1),IFERROR(cell,7)+value_16)",
            65_538.0,
        ),
        (
            "=LET([1],cell,XLOOKUP(2,B1:B3,C1:C3),cell+ROW(cell)+value_16)",
            65_558.0,
        ),
        ("=LET([1],cell,IF(B1>0,B2,B3),cell+value_16)", 65_538.0),
        (
            "=LET([1],add,LET(one,1,LAMBDA(x,x+one)),add(3)+value_16)",
            65_540.0,
        ),
    ];

    fn written_out(case: &str) -> String {
        let (before, rest) = case.split_once('[').unwrap();
        let (first, after) = rest.split_once(']').unwrap();
        let mut formula = format!("{before}value_0,{first}");
        for index in 1..=16 {
            formula.push_str(&format!(",value_{index},value_{0}+value_{0}", index - 1));
        }
        formula + after
    }

    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 12);
    for (row, (single, tenfold)) in [(1.0, 10.0), (2.0, 20.0), (3.0, 30.0)].iter().enumerate() {
        store.set_number(sheet, row, 1, *single, 0);
        store.set_number(sheet, row, 2, *tenfold, 0);
    }
    for (row, (case, _)) in CASES.iter().enumerate() {
        store.set_formula(sheet, row, 0, &written_out(case), 0);
    }
    store.recompute(sheet);

    for (row, (case, expected)) in CASES.iter().enumerate() {
        let shown = number(&store, sheet, row, 0);
        assert!((shown - expected).abs() < 1e-6, "{case}: {shown}");
    }
}

#[test]
fn array_operators_broadcast_each_axis_and_keep_element_errors() {
    #[expect(
        clippy::type_complexity,
        reason = "a literal case table, formula by formula"
    )]
    let cases: &[(&str, usize, &[&str])] = &[
        ("={1,2,3}+{10;20}", 3, &["11", "12", "13", "21", "22", "23"]),
        ("={1;2}+{10;20;30}", 1, &["11", "22", "#N/A"]),
        ("={1,2}+{10,20,30}", 3, &["11", "22", "#N/A"]),
        ("={1,2,3}-{1;2}", 3, &["0", "1", "2", "-1", "0", "1"]),
        ("={1,2,3}*10", 3, &["10", "20", "30"]),
        ("={4,6,8}/{2,0,4}", 3, &["2", "#DIV/0!", "2"]),
        ("={2,0,3}^{3,-1,2}", 3, &["8", "#DIV/0!", "9"]),
        ("={\"a\",\"b\"}&{1;2}", 2, &["a1", "b1", "a2", "b2"]),
        ("=-{1,-2,3}%", 3, &["-0.01", "0.02", "-0.03"]),
        // Array constant text: spacing, signs, a doubled quote, and logical
        // values and errors in any case.
        ("={ -1.5 , +2 }*1", 2, &["-1.5", "2"]),
        ("={\"a\"\"b\";#n/a}&\"\"", 1, &["a\"b", "#N/A"]),
        (
            "={true,False;#DIV/0!,#REF!}*1",
            2,
            &["1", "0", "#DIV/0!", "#REF!"],
        ),
        // Unary plus returns each element unchanged (Excel 16.0.20625).
        ("=+{1,\"a\"}", 2, &["1", "a"]),
        ("={1,#N/A,\"bad\",4}+1", 4, &["2", "#N/A", "#VALUE!", "5"]),
        ("=SEQUENCE(2,2)*2", 2, &["2", "4", "6", "8"]),
        ("=FILTER({1;2;3},{TRUE;FALSE;TRUE})+10", 1, &["11", "13"]),
        ("=-LET(x,SEQUENCE(3),1)", 1, &["-1"]),
        ("=+LET(x,SEQUENCE(3),2)", 1, &["2"]),
        ("=LET(x,SEQUENCE(3),25)%", 1, &["0.25"]),
        ("=H1#*10", 1, &["#REF!"]),
        ("=-H1#", 1, &["#REF!"]),
    ];
    for &(source, columns, expected) in cases {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(8, 8);
        store.set_formula(sheet, 0, 0, source, 0);
        store.recompute(sheet);
        for (index, expected) in expected.iter().enumerate() {
            let row = index.div_euclid(columns);
            let column = index % columns;
            if let Ok(expected_number) = expected.parse::<f64>() {
                assert_eq!(string(&store, sheet, row, column), None, "{source}");
                assert_close(number(&store, sheet, row, column), expected_number);
            } else {
                assert_eq!(
                    string(&store, sheet, row, column).as_deref(),
                    Some(*expected),
                    "{source}"
                );
            }
        }
    }
}
