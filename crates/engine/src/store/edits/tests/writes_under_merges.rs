//! What new content does to merged cells.

use sheetwrite_document::{EditStatus, ProblemCode};

use super::{apply, check, codes, put, store, write};

struct RecordedWrite {
    merged: &'static str,
    edit: &'static str,
    /// What A1:A6 hold afterwards.
    left: &'static str,
    stays_merged: bool,
    code: Option<ProblemCode>,
}

/// Recorded in Excel 16.0 with real keys, with 1 in A1, 3, 2 and 1 in A4:A6, and 10, 20 and
/// 30 in E1:E3. The warnings are ours: Excel drops those values without a word.
const RECORDED_WRITES: &[RecordedWrite] = &[
    RecordedWrite {
        merged: "A1:A3",
        edit: r#"{"action":"copyCells","source":"Data!E1:E3","target":"Data!A1"}"#,
        left: "[[10],[20],[30],[3],[2],[1]]",
        stays_merged: false,
        code: None,
    },
    RecordedWrite {
        merged: "A1:A3",
        edit: r#"{"action":"copyCells","source":"Data!E1","target":"Data!A1:A3"}"#,
        left: "[[10],[null],[null],[3],[2],[1]]",
        stays_merged: true,
        code: None,
    },
    RecordedWrite {
        merged: "A1:A3",
        edit: r#"{"action":"copyCells","source":"Data!E1","target":"Data!A1:A5"}"#,
        left: "[[10],[10],[10],[10],[10],[1]]",
        stays_merged: false,
        code: None,
    },
    RecordedWrite {
        merged: "A1:A3",
        edit: r#"{"action":"copyCells","source":"Data!E1:E3","target":"Data!A1","parts":["values"]}"#,
        left: "[[1],[null],[null],[3],[2],[1]]",
        stays_merged: true,
        code: Some(ProblemCode::SplitsMerge),
    },
    RecordedWrite {
        merged: "A1:A3",
        edit: r#"{"action":"writeCells","target":"Data!A1:A3","values":[[10],[20],[30]]}"#,
        left: "[[10],[null],[null],[3],[2],[1]]",
        stays_merged: true,
        code: Some(ProblemCode::UnderMerge),
    },
    RecordedWrite {
        merged: "A1:A3",
        edit: r#"{"action":"writeCells","target":"Data!A2","values":5}"#,
        left: "[[1],[null],[null],[3],[2],[1]]",
        stays_merged: true,
        code: Some(ProblemCode::UnderMerge),
    },
    RecordedWrite {
        merged: "A1:A3",
        edit: r#"{"action":"enterText","target":"Data!A1:A5","text":"8"}"#,
        left: "[[8],[null],[null],[8],[8],[1]]",
        stays_merged: true,
        code: None,
    },
    RecordedWrite {
        merged: "A2:A4",
        edit: r#"{"action":"fillCells","source":"Data!A1","target":"Data!A2:A4"}"#,
        left: "[[1],[1],[1],[1],[2],[1]]",
        stays_merged: false,
        code: None,
    },
];

#[test]
fn new_content_does_to_merged_cells_what_it_does_in_excel() {
    for case in RECORDED_WRITES {
        let mut store = store();
        // The merge A2:A4 has nothing in its cells.
        let below = if case.merged == "A1:A3" {
            "[[1],[null],[null],[3],[2],[1]]"
        } else {
            "[[1],[null],[null],[null],[2],[1]]"
        };
        for (target, values) in [("Data!A1:A6", below), ("Data!E1:E3", "[[10],[20],[30]]")] {
            apply(&mut store, &write(target, values));
        }
        let merge = format!(r#"{{"id":"m","area":"{}"}}"#, case.merged);
        put(&mut store, &[("merge", &merge)]);

        let (result, made) = apply(&mut store, &format!("[{}]", case.edit));

        let found = codes(&result).into_iter().map(|(code, _)| code);
        assert!(found.eq(case.code), "{}: {result:?}", case.edit);
        let left = check(&mut store, &write("Data!A1:A6", case.left));
        assert_eq!(left.status, EditStatus::Unchanged, "{}", case.edit);
        let merges = store.sheet_objects(0, "merge").unwrap();
        assert_eq!(merges.contains("\"m\""), case.stays_merged, "{}", case.edit);

        if let Some(edit) = made {
            store.make_undo(&edit.changes.undo).unwrap();
            let back = check(&mut store, &write("Data!A1:A6", below));
            assert_eq!(back.status, EditStatus::Unchanged, "undo of {}", case.edit);
            let merges = store.sheet_objects(0, "merge").unwrap();
            assert!(merges.contains("\"m\""), "undo of {}", case.edit);
        }
    }
}

/// The same text beside the merge isn't missed there, and an empty one takes nothing away.
#[test]
fn text_for_nothing_but_covered_cells_is_reported() {
    for (target, text, reported) in [
        ("Data!B1", "8", Some("Data!B1")),
        ("Data!B1,C2", "8", Some("Data!B1,C2")),
        ("Data!B1:C1", "8", None),
        ("Data!A1:B1", "8", None),
        ("Data!B1,D5", "8", None),
        ("Data!B1", "", None),
    ] {
        let mut store = store();
        put(
            &mut store,
            &[
                ("merge", r#"{"id":"m","area":"A1:B1"}"#),
                ("merge", r#"{"id":"n","area":"B2:C2"}"#),
            ],
        );
        let edit = format!(r#"[{{"action":"enterText","target":"{target}","text":"{text}"}}]"#);

        let (result, _) = apply(&mut store, &edit);

        let under_merge: Vec<_> = codes(&result)
            .into_iter()
            .filter(|(code, _)| *code == ProblemCode::UnderMerge)
            .collect();
        let expected: Vec<_> = reported
            .map(|place| (ProblemCode::UnderMerge, place.to_owned()))
            .into_iter()
            .collect();
        assert_eq!(under_merge, expected, "{target} {text:?}");
    }
}

/// Nothing is written to a covered cell, so its lock has nothing to say. But a merge only goes
/// as a whole.
#[test]
fn a_lock_on_a_covered_cell_counts_only_when_the_merge_would_go() {
    for (edit, expected, shown) in [
        (
            r#"{"action":"writeCells","target":"Data!A1:A3","values":[[10],[null],[null]]}"#,
            None,
            10.0,
        ),
        (
            r#"{"action":"copyCells","source":"Data!E1:E3","target":"Data!A1"}"#,
            Some(ProblemCode::Protected),
            1.0,
        ),
    ] {
        let mut store = store();
        let cells = [
            ("Data!A1:A4", "[[1],[null],[null],[3]]"),
            ("Data!E1:E3", "[[10],[20],[30]]"),
        ];
        for (target, values) in cells {
            apply(&mut store, &write(target, values));
        }
        let closed = r#"{"id":"r","areas":["A2"],"permission":"finance"}"#;
        put(
            &mut store,
            &[
                ("merge", r#"{"id":"m","area":"A1:A3"}"#),
                ("protectedRange", closed),
            ],
        );

        let (result, _) = apply(&mut store, &format!("[{edit}]"));

        let found: Vec<_> = codes(&result).into_iter().map(|(code, _)| code).collect();
        assert!(
            found.iter().all(|code| Some(*code) == expected),
            "{edit}: {result:?}"
        );
        assert_eq!(found.is_empty(), expected.is_none(), "{edit}");
        let numbers = [0, 1, 2, 3].map(|row| store.get_cell(0, row, 0).num());
        assert_eq!(numbers, [shown, 0.0, 0.0, 3.0], "{edit}");
        assert!(store.sheet_objects(0, "merge").unwrap().contains("\"m\""));
    }
}
