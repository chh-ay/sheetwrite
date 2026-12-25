use super::FormulaTokens;

#[test]
fn a_formula_says_which_functions_and_names_it_needs() {
    for (formula, calls, names) in [
        ("=SUM(A1:B2,Data!C:C)*2", "SUM", ""),
        ("=IFERROR(MYMACRO(A1),Rate)", "IFERROR MYMACRO", "Rate"),
        ("=Tax+TRUE+A1", "", "Tax"),
        ("=\"MACRO(Rate)\"&'My Rate'!A1", "", ""),
        ("=LET(f,LAMBDA(n,n),f(Rate))", "LET LAMBDA f", "f n n Rate"),
        ("=SUM(Sales[Price])", "SUM", "Sales"),
        ("=LOG10(A1)+ü", "LOG10", "ü"),
        ("=SUM({1,2;3,4})", "SUM", ""),
    ] {
        let tokens = FormulaTokens::of(formula);
        let joined = |texts: Vec<&str>| texts.join(" ");

        assert_eq!(joined(tokens.calls(&[]).collect()), calls, "{formula}");
        let bare_names = tokens.bare_names(&[]).map(|bare| bare.name);
        assert_eq!(joined(bare_names.collect()), names, "{formula}");
    }
}

/// `x` and `sales` have a value of their own in each formula.
#[test]
fn a_local_name_means_a_variable_only_where_one_can_stand() {
    let local_names = ["x".to_owned(), "sales".to_owned()];
    for (formula, calls, names) in [
        ("=LET(x,1,X)", "LET", ""),
        ("=LET(x,LAMBDA(n,n),x(1))", "LET LAMBDA", "n n"),
        ("=LET(x,1,x)+Data!x", "LET", "x"),
        ("=LET(x,1,x)+Data!x(1)", "LET x", ""),
        ("=LET(sales,1,sales)+SUM(Sales[Price])", "LET SUM", "Sales"),
        ("=LAMBDA(a,[x],a)(1)", "LAMBDA", "a a"),
    ] {
        let tokens = FormulaTokens::of(formula);

        let called: Vec<_> = tokens.calls(&local_names).collect();
        let bare: Vec<_> = tokens
            .bare_names(&local_names)
            .map(|bare| bare.name)
            .collect();
        assert_eq!(
            (called.join(" "), bare.join(" ")),
            (calls.into(), names.into()),
            "{formula}"
        );
    }
}

#[test]
fn a_bare_name_knows_the_function_it_is_given_to() {
    for (formula, function) in [
        ("=BYROW(A1:B2,SUM)", Some("BYROW")),
        ("=GROUPBY(ABS(A1:A2),(B1:B2),SUM)", Some("GROUPBY")),
        ("=ABS(1)+(Rate)", None),
        ("=Rate", None),
    ] {
        let tokens = FormulaTokens::of(formula);
        let found: Vec<_> = tokens.bare_names(&[]).map(|bare| bare.given_to).collect();

        assert_eq!(found, [function], "{formula}");
    }
}

#[test]
fn a_formula_says_which_cells_it_reads() {
    for (formula, references) in [
        ("=A1+$B$2", "A1 B2"),
        ("=SUM(Data!A1:B2)+C3", "Data!A1:B2 C3"),
        ("='It''s'!A1&LOG10(2)", "'It''s'!A1"),
        ("=SUM(A:B,2:3,$C$1)", "A1:B1048576 A2:XFD3 C1"),
        ("=\"Größe\"&D4", "D4"),
    ] {
        let spelled: Vec<String> = FormulaTokens::of(formula)
            .references()
            .iter()
            .map(|reference| {
                let (first, last) = (reference.area.first(), reference.area.last());
                let sheet = reference.sheet_name.map(|name| format!("{name}!"));
                let mut ends = vec![first];
                ends.extend((last != first).then_some(last));
                let cells: Vec<String> = ends
                    .into_iter()
                    .map(|cell| {
                        let mut text = String::new();
                        let column = cell.col.index();
                        sheetwrite_base::a1_notation::write_column_letters(column, &mut text);
                        format!("{text}{}", cell.row.index() + 1)
                    })
                    .collect();
                format!("{}{}", sheet.unwrap_or_default(), cells.join(":"))
            })
            .collect();

        assert_eq!(spelled.join(" "), references, "{formula}");
    }
}

#[test]
fn a_formula_says_which_workbooks_it_links_to_in_quotes() {
    let tokens = FormulaTokens::of(
        "='[1]My data'!A1+'C:\\[Old.xlsx]A'!B2+'plain'!C3+[2]Data!D4+'C:\\a]b\\[New.xlsx]A'!E5",
    );

    let found: Vec<_> = tokens.quoted_workbooks().collect();
    let sheets: Vec<_> = tokens.sheet_names().collect();

    assert_eq!(found, ["[1]", "[Old.xlsx]", "[New.xlsx]"]);
    assert_eq!(
        sheets,
        [
            "'[1]My data'",
            "'C:\\[Old.xlsx]A'",
            "'plain'",
            "'C:\\a]b\\[New.xlsx]A'"
        ]
    );
}

#[test]
fn a_formula_says_which_text_a_function_gets() {
    let tokens = FormulaTokens::of("=CELL(\"width\",A1)&cell(B1)&CELL(\"row\")&CELL(\"a\"&\"b\")");

    let found: Vec<_> = tokens
        .texts_given_to("CELL")
        .map(|first| (first.text, first.has_another))
        .collect();

    assert_eq!(
        found,
        [
            (Some("width"), true),
            (None, false),
            (Some("row"), false),
            (None, false)
        ]
    );
}
