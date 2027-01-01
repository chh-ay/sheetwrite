//! Formula text rewrites for paste, fill and conditional-format rules.
//! `packages/core/test/a1.test.ts` checks the common cases through the
//! public `shiftA1Refs` and `remapFormulaA1Refs`, which call these
//! rewrites; the cases here are the ones it does not reach.

use crate::formula_rewrite::{formula_after_edit, rename_formula_sheet, translate_formula};

#[test]
fn copies_move_relative_parts_and_leave_the_rest_as_written() {
    // (source, rows moved, columns moved, rewritten source)
    let copies = [
        ("=SUM($A:A,$1:2)", 1, 1, "=SUM($A:B,$1:3)"),
        ("=SUM(A:A)", 5, 0, "=SUM(A:A)"),
        // A copy can move a relative edge past an absolute one; each edge
        // keeps its own `$` marker, as Excel writes it.
        ("=A$5:A10", -8, 0, "=A$5:A2"),
        ("=$B1:A1", 0, 3, "=D1:$B1"),
        ("=Sheet2!A1#+1", 0, -1, "=#REF!+1"),
        (
            "= sum( a1 , $B$2 ) & \"A1\" & 'A1 sheet'!c3",
            1,
            0,
            "= sum( A2 , $B$2 ) & \"A1\" & 'A1 sheet'!C4",
        ),
        ("=Table1[Col]+A1", 1, 0, "=Table1[Col]+A2"),
        // Text that does not lex stays unchanged.
        ("=A1&\"open", 1, 0, "=A1&\"open"),
    ];
    for (source, rows, columns, rewritten) in copies {
        assert_eq!(
            translate_formula(source, rows, columns),
            rewritten,
            "{source} copied by {rows} rows and {columns} columns"
        );
    }
}

#[test]
fn row_edits_move_the_references_on_their_sheet() {
    // (source, edit, rewritten source)
    let edits = [
        ("=SUM(A1:A5)", &[1, 3, 2][..], "=SUM(A1:A3)"),
        ("=$A$2+A:A", &[0, 0, 2], "=$A$4+A:A"),
        ("=Sheet2!A3+A3", &[0, 0, 1], "=Sheet2!A3+A4"),
        ("=SUM(A1:A10)", &[2, 1, 2, 8], "=SUM(A1:A8)"),
    ];

    for (source, edit, rewritten) in edits {
        assert_eq!(
            formula_after_edit(source, "Data", true, edit),
            rewritten,
            "{source} after {edit:?}"
        );
    }
}

/// A sort moves each row as a unit and adjusts the formulas of that row for
/// its own move only (Microsoft Support, "Overview of formulas in Excel":
/// relative references change when the formula cell moves).
#[test]
fn a_sort_moves_only_the_relative_rows_of_a_formula() {
    use crate::formula_rewrite::sort_formula;

    // (source, rows the formula's cell moves, rewritten source)
    let sorts = [
        ("=A1+B3", -1, "=#REF!+B2"),
        ("=$A$1+A$1+$A1", 2, "=$A$1+A$1+$A3"),
        ("=SUM(B:B)+C2", 1, "=SUM(B:B)+C3"),
        ("=[@Qty]*Rate", 4, "=[@Qty]*Rate"),
    ];
    for (source, rows, rewritten) in sorts {
        assert_eq!(
            sort_formula(source, rows),
            rewritten,
            "{source} moved {rows} rows"
        );
    }
}

/// Deleting a sheet turns the references to it into `#REF!`, as Excel
/// shows them, and leaves the rest of the text as written. Method: one
/// formula per shape of reference, each against its text after the deletion.
#[test]
fn a_deleted_sheet_leaves_ref_errors_where_its_references_were() {
    use crate::formula_rewrite::remove_formula_sheet;

    // (source, deleted sheet, rewritten source)
    let deletions = [
        ("=Data!$A$1>5", "data", "=#REF!>5"),
        (
            "= SUM( 'My Data'!A1:B2 ) + a1",
            "My Data",
            "= SUM( #REF! ) + a1",
        ),
        (
            "=Data!A1:Data!B2+Data!A:A+Data!1:2",
            "Data",
            "=#REF!+#REF!+#REF!",
        ),
        ("=Data!A1#&'It''s'!A1", "It's", "=Data!A1#&#REF!"),
        // A name scoped to the sheet goes with it.
        ("=Data!Rate*2", "Data", "=#REF!*2"),
        // Another sheet, a 3-D span, another workbook and text stay.
        ("=Data2!A1+Data:Last!A1", "Data", "=Data2!A1+Data:Last!A1"),
        (
            "=[Book.xlsx]Data!A1&\"Data!A1\"",
            "Data",
            "=[Book.xlsx]Data!A1&\"Data!A1\"",
        ),
        // Text that does not lex stays unchanged.
        ("=Data!A1&\"open", "Data", "=Data!A1&\"open"),
    ];
    for (source, sheet, rewritten) in deletions {
        assert_eq!(remove_formula_sheet(source, sheet), rewritten, "{source}");
    }
}

/// Renaming a table or a column updates the structured references that name
/// it, as Excel updates formulas: "Rename an Excel table" and "Using
/// structured references with Excel tables" on Microsoft Support.
mod structured_renames {
    use crate::formula_rewrite;

    /// The column argument of a table rename.
    const NO_COLUMN: &str = "";

    fn rename_structured_reference(source: &str, table: &str, column: &str, to: &str) -> String {
        let (before, after) = ([column.to_owned()], [to.to_owned()]);
        formula_rewrite::rename_structured_reference(source, table, &before, &after)
    }

    #[test]
    fn two_columns_trade_their_names() {
        let names = ["Units".to_owned(), "Price".to_owned()];
        let traded = ["Price".to_owned(), "Units".to_owned()];
        let source = "=Sales[Units]*Sales[Price]+Sales[[Units]:[Price]]";
        assert_eq!(
            formula_rewrite::rename_structured_reference(source, "Sales", &names, &traded),
            "=Sales[Price]*Sales[Units]+Sales[[Price]:[Units]]"
        );
    }

    #[test]
    fn a_table_rename_updates_its_references_only() {
        assert_eq!(
            rename_structured_reference(
                "=SUM(orders[amount]) / SUM(Orders2[amount])",
                "ORDERS",
                NO_COLUMN,
                "Sales"
            ),
            "=SUM(Sales[amount]) / SUM(Orders2[amount])"
        );
        assert_eq!(
            rename_structured_reference(
                "=orders[[#Headers],[amount]]&\"orders[x]\"",
                "orders",
                NO_COLUMN,
                "Sales"
            ),
            "=Sales[[#Headers],[amount]]&\"orders[x]\""
        );
        // Text that does not lex stays unchanged.
        assert_eq!(
            rename_structured_reference("=\"open", "orders", NO_COLUMN, "x"),
            "=\"open"
        );
    }

    #[test]
    fn a_column_rename_updates_that_tables_column_in_every_section() {
        assert_eq!(
            rename_structured_reference(
                "=SUM(orders[Amount])+orders[@amount]+LEN(orders[[#Totals],[AMOUNT]])+other[amount]+orders[qty]",
                "Orders",
                "amount",
                "Net"
            ),
            "=SUM(orders[Net])+orders[@Net]+LEN(orders[[#Totals],[Net]])+other[amount]+orders[qty]"
        );
    }

    #[test]
    fn an_empty_table_renames_unqualified_references() {
        assert_eq!(
            rename_structured_reference(
                "=[Total Sales]/orders[total sales]+[Other]",
                "",
                "total sales",
                "Revenue"
            ),
            "=[Revenue]/orders[total sales]+[Other]"
        );
    }
}

#[test]
fn a_kept_formula_text_follows_an_edit_of_any_sheet() {
    let after = |source: &str, on_edited_sheet, edit: &[u32]| {
        formula_after_edit(source, "O'Neil", on_edited_sheet, edit)
    };
    let row_above = [0, 0, 1];
    for (source, on_the_sheet, on_another) in [
        ("=B8*2", "=B9*2", "=B8*2"),
        (
            "= sum( $B$8 , a1:A3 )",
            "= sum( $B$9 , A2:A4 )",
            "= sum( $B$8 , a1:A3 )",
        ),
        (
            "='O''Neil'!B8+Other!B8",
            "='O''Neil'!B9+Other!B8",
            "='O''Neil'!B9+Other!B8",
        ),
        ("='o''neil'!B8#", "='o''neil'!B9#", "='o''neil'!B9#"),
        (
            "=SUM('O''Neil:Other'!B8)",
            "=SUM('O''Neil:Other'!B8)",
            "=SUM('O''Neil:Other'!B8)",
        ),
        (
            "='[Book.xlsx]O''Neil'!B8",
            "='[Book.xlsx]O''Neil'!B8",
            "='[Book.xlsx]O''Neil'!B8",
        ),
        (
            "=Sales[Qty]+Rate&\"B8\"",
            "=Sales[Qty]+Rate&\"B8\"",
            "=Sales[Qty]+Rate&\"B8\"",
        ),
        (
            "=SUM(A5:A1048576,A:A)",
            "=SUM(A6:A1048576,A:A)",
            "=SUM(A5:A1048576,A:A)",
        ),
        ("=B8&\"", "=B8&\"", "=B8&\""),
    ] {
        assert_eq!(after(source, true, &row_above), on_the_sheet, "{source}");
        assert_eq!(after(source, false, &row_above), on_another, "{source}");
    }
}

#[test]
fn a_kept_formula_text_follows_every_kind_of_edit() {
    let after = |edit: &[u32]| formula_after_edit("=C5+SUM(B2:D9)", "Data", true, edit);
    for (edit, expected) in [
        (&[0, 4, 2][..], "=C7+SUM(B2:D11)"),
        (&[1, 4, 1], "=#REF!+SUM(B2:D8)"),
        (&[2, 4, 1, 9], "=C10+SUM(B2:D8)"),
        (&[3, 2, 1], "=D5+SUM(B2:E9)"),
        (&[4, 1, 1], "=B5+SUM(B2:C9)"),
        (&[5, 2, 1, 5], "=F5+SUM(B2:C9)"),
        (&[6, 4, 2, 1, 1, 0, 0], "=A1+SUM(B2:D9)"),
        (&[6, 8, 1, 1, 3, 19, 1], "=C5+SUM(B2:D20)"),
        (&[7, 1, 1, 100, 3, 3, 1], "=C7+SUM(B4:D11)"),
        // Several edits, each on the sheet that the one before it left.
        (&[0, 0, 1, 0, 0, 1, 1, 6, 1], "=#REF!+SUM(B4:D10)"),
        (&[2, 4, 1, 9, 1, 0, 2], "=C8+SUM(B1:D6)"),
        // Neither an edit nor lines that exist.
        (&[0, 4], "=C5+SUM(B2:D9)"),
        (&[9, 4, 1], "=C5+SUM(B2:D9)"),
        (&[0, 1_048_576, 1], "=C5+SUM(B2:D9)"),
    ] {
        assert_eq!(after(edit), expected, "{edit:?}");
    }
}

#[test]
fn a_kept_formula_text_follows_a_renamed_sheet() {
    for (source, renamed) in [
        ("=Data!B8*2", "='O''Neil 2'!B8*2"),
        (
            "= sum('data'!$B$8, Other!A1 )",
            "= sum('O''Neil 2'!$B$8, Other!A1 )",
        ),
        ("=Data!Rate+Data!A1#", "='O''Neil 2'!Rate+'O''Neil 2'!A1#"),
        ("=SUM(Data:Other!B8)", "=SUM('O''Neil 2:Other'!B8)"),
        ("=SUM(Data:'My Plan'!B8)", "=SUM('O''Neil 2:My Plan'!B8)"),
        ("=SUM('My Plan':Data!B8)", "=SUM('My Plan:O''Neil 2'!B8)"),
        ("=[Book.xlsx]Data!B8", "=[Book.xlsx]Data!B8"),
        ("=Database!B8&\"Data!B8\"", "=Database!B8&\"Data!B8\""),
    ] {
        assert_eq!(rename_formula_sheet(source, "Data", "O'Neil 2"), renamed);
    }

    let quoted = "='O''Neil 2'!B8+'My Data'!B8";
    assert_eq!(
        rename_formula_sheet(quoted, "o'neil 2", "Data"),
        "=Data!B8+'My Data'!B8"
    );
    assert_eq!(
        rename_formula_sheet("=SUM(Data:'My Plan'!B8)", "my plan", "Plan"),
        "=SUM(Data:Plan!B8)"
    );
}
