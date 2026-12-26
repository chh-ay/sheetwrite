//! Fills with a series, on a real store. The results are Excel's.

use sheetwrite_document::edit::EditStatus;
use sheetwrite_document::problem::ProblemCode;

use super::{apply, codes, store};
use crate::store::CellStore;

/// The source begins in A4, so that three cells are above it.
const SOURCE_ROW: usize = 3;

/// Types the cells down from a row, `'7` as a text and `.` as a blank cell.
fn typed(store: &mut CellStore, first_row: usize, shown: &str) -> usize {
    let cells: Vec<_> = shown.split(", ").collect();
    for (row, cell) in (first_row + 1..).zip(&cells) {
        let edit = match cell.strip_prefix('\'') {
            _ if *cell == "." => continue,
            Some(text) => {
                format!(r#"[{{"action":"writeCells","target":"Data!A{row}","values":"{text}"}}]"#)
            }
            None => {
                format!(r#"[{{"action":"enterText","target":"Data!A{row}","text":"{cell}"}}]"#)
            }
        };
        assert_eq!(codes(&apply(store, &edit).0), [], "{cell}");
    }
    cells.len()
}

fn fill(source: &str, target: &str, more: &str) -> String {
    format!(r#"[{{"action":"fillCells","source":"Data!{source}","target":"Data!{target}"{more}}}]"#)
}

#[test]
#[expect(clippy::too_many_lines, reason = "one table of Excel's fills")]
fn a_fill_goes_on_as_in_excel() {
    let lists = r#""series","customLists":[["High","Medium","Low"]]"#;

    for (kind, source, after, before) in [
        (r#""auto""#, "5", "5, 5", "5, 5, 5"),
        (r#""series""#, "5", "6, 7", "2, 3, 4"),
        (r#""copy""#, "1, 2", "1, 2, 1", "2, 1, 2"),
        (r#""auto""#, "3, 1", "-1, -3", "9, 7, 5"),
        (r#""auto""#, "0.1, 0.2", "0.3, 0.4", "-0.2, -0.1, 0"),
        (
            r#""auto""#,
            "1, 2, 4",
            "5.333333333, 6.833333333",
            "-3.666666667, -2.166666667, -0.666666667",
        ),
        (r#""auto""#, "5%", "5%, 5%", "5%, 5%, 5%"),
        (r#""series""#, "5%", "105%, 205%", "-295%, -195%, -95%"),
        (r#""series""#, "TRUE", "TRUE, TRUE", "TRUE, TRUE, TRUE"),
        (r#""auto""#, "'7", "'8, '9", "'4, '5, '6"),
        // Runs of one kind go on by themselves.
        (r#""auto""#, "1, x", "2, x, 3", "x, 0, x"),
        (r#""auto""#, "1, .", "2, ., 3", "., 0, ."),
        (r#""auto""#, "1, 2, x, 5", "3, 4, x, 6, 5", "0, x, 4"),
        // Below 0, a text has no sign.
        (
            r#""auto""#,
            "Item 1",
            "Item 2, Item 3",
            "Item 2, Item 1, Item 0",
        ),
        (
            r#""auto""#,
            "Item 1, Item 3",
            "Item 5, Item 7",
            "Item 5, Item 3, Item 1",
        ),
        (
            r#""auto""#,
            "Item 09",
            "Item 10, Item 11",
            "Item 06, Item 07, Item 08",
        ),
        (
            r#""auto""#,
            "1 item",
            "2 item, 3 item",
            "2 item, 1 item, 0 item",
        ),
        (r#""auto""#, "a1b2", "a1b3, a1b4", "a1b1, a1b0, a1b1"),
        (
            r#""auto""#,
            "1st place",
            "2nd place, 3rd place, 4th place",
            "2nd place, 1st place, 0th place",
        ),
        (r#""auto""#, "Qtr 3", "Qtr 4, Qtr 1", "Qtr 4, Qtr 1, Qtr 2"),
        (r#""auto""#, "a, b", "a, b, a", "b, a, b"),
        (
            r#""auto""#,
            "monday",
            "tuesday, wednesday",
            "friday, saturday, sunday",
        ),
        (r#""auto""#, "JAN", "FEB, MAR", "OCT, NOV, DEC"),
        (r#""auto""#, "Jan, Mar", "May, Jul", "Jul, Sep, Nov"),
        // `May` is a long name and a short one.
        (r#""auto""#, "May", "June, July", "February, March, April"),
        (r#""auto""#, "May, Jun", "Jul, Aug", "Feb, Mar, Apr"),
        // Uneven steps
        (r#""auto""#, "Jan, Feb, May", "Jan, Feb", "Jan, Feb, May"),
        (
            r#""auto""#,
            "Item 1, Item 5, Item 6, Item 7",
            "Item 1, Item 5",
            "Item 5, Item 6, Item 7",
        ),
        (lists, "High, Low", "Medium, High", "High, Low, Medium"),
        (
            r#""auto""#,
            "1/31/2026",
            "2/1/2026, 2/2/2026",
            "1/28/2026, 1/29/2026, 1/30/2026",
        ),
        (
            r#""auto""#,
            "1/31/2026, 2/28/2026",
            "3/31/2026, 4/30/2026",
            "10/31/2025, 11/30/2025, 12/31/2025",
        ),
        (
            r#""auto""#,
            "1/5/2026, 1/12/2026",
            "1/19/2026, 1/26/2026",
            "12/15/2025, 12/22/2025, 12/29/2025",
        ),
        (
            r#""auto""#,
            "1/5/2025, 1/5/2026",
            "1/5/2027, 1/5/2028",
            "1/5/2022, 1/5/2023, 1/5/2024",
        ),
        (r#""auto""#, "9:00", "10:00, 11:00", "6:00, 7:00, 8:00"),
        (
            r#""auto""#,
            "9:00, 9:30",
            "10:00, 10:30",
            "7:30, 8:00, 8:30",
        ),
        // January 3 is a Saturday.
        (
            r#""weekdays""#,
            "1/3/2026",
            "1/5/2026, 1/6/2026",
            "12/31/2025, 1/1/2026, 1/2/2026",
        ),
        (
            r#""months""#,
            "1/31/2026",
            "2/28/2026, 3/31/2026",
            "10/31/2025, 11/30/2025, 12/31/2025",
        ),
        (
            r#""years""#,
            "2/29/2024",
            "2/28/2025, 2/28/2026",
            "2/28/2021, 2/28/2022, 2/28/2023",
        ),
    ] {
        let mut expected = store();
        typed(&mut expected, 0, before);
        let count = typed(&mut expected, SOURCE_ROW, source);
        let end = SOURCE_ROW + count;
        let after_count = typed(&mut expected, end, after);

        let mut filled = store();
        typed(&mut filled, SOURCE_ROW, source);
        let from = format!("A4:A{end}");
        for target in [
            "A1:A3".to_owned(),
            format!("A{}:A{}", end + 1, end + after_count),
        ] {
            let edit = fill(&from, &target, &format!(r#","fill":{kind}"#));
            assert_eq!(codes(&apply(&mut filled, &edit).0), [], "{kind} {source}");
        }

        for row in 0..end + after_count {
            let (cell, wanted) = (filled.get_cell(0, row, 0), expected.get_cell(0, row, 0));
            let case = format!(
                "{kind} {source}: A{} is {} {:?}",
                row + 1,
                cell.num(),
                cell.string()
            );
            assert_eq!(cell.string(), wanted.string(), "{case}");
            assert!((cell.num() - wanted.num()).abs() < 1e-8, "{case}");
            assert_eq!(
                filled.styles_as_json(&[cell.style()]),
                expected.styles_as_json(&[wanted.style()]),
                "{case}"
            );
        }
    }
}

#[test]
fn a_fill_goes_right_line_by_line_and_formulas_follow() {
    let mut store = store();
    let source = r#"[{"action":"writeCells","target":"Data!A1:B2","values":[[1,3],["x 1",{"formula":"=A1*2"}]]}]"#;
    apply(&mut store, source);
    let filled = apply(&mut store, &fill("A1:B2", "C1:E2", r#","fill":"auto""#)).0;
    assert_eq!(codes(&filled), []);

    let numbers = [2, 3, 4].map(|column| store.get_cell(0, 0, column).num());
    assert_eq!(numbers, [5.0, 7.0, 9.0]);
    assert_eq!(store.get_cell(0, 1, 2).string().as_deref(), Some("x 2"));
    assert_eq!(store.formula_source(0, 1, 3).as_deref(), Some("=C1*2"));
    assert_eq!(store.get_cell(0, 1, 4).string().as_deref(), Some("x 3"));

    let again = apply(&mut store, &fill("A1:B2", "C1:E2", r#","fill":"auto""#)).0;
    assert_eq!(again.status, EditStatus::Unchanged);
}

#[test]
fn a_fill_has_to_lie_beside_its_source() {
    let mut store = store();
    for (source, target) in [
        ("A1:A2", "A2:A5"),
        ("A1:A2", "B3:B5"),
        ("A1,C1", "A2:A5"),
        ("A1:A2", "A3:B5"),
    ] {
        let refused = apply(&mut store, &fill(source, target, "")).0;
        assert_eq!(
            codes(&refused)[0].0,
            ProblemCode::InvalidEdit,
            "{source} to {target}"
        );
    }
}
