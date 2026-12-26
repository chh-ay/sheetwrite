use sheetwrite_base::Axis;
use sheetwrite_document::{EditStatus, KeptLines, ProblemCode, SheetId, UndoOptions};

use super::{codes, empty, make, protect, shown, with_table, write, write_as_other, INSERT_ROW_1};
use crate::store::edits::made_changes::tests::Content;
use crate::store::pivot_tests::{fixture, make_fixture_pivot};
use crate::workbook::Workbook;
use crate::KeptLinesOfSheets;

fn version() -> Workbook {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1:B2", "[[1,2],[3,4]]");
    workbook
}

fn restore(workbook: &mut Workbook, version: &Workbook) -> sheetwrite_document::EditResult {
    workbook.restore(
        version,
        &KeptLinesOfSheets::default(),
        &UndoOptions::default(),
    )
}

/// The rows behind an inserted first one.
fn below_row_1() -> KeptLinesOfSheets {
    let kept = KeptLines {
        first: 1,
        count: 8,
        earlier_first: Some(0),
    };
    let rows = (SheetId::new("s1").unwrap(), Axis::Row);
    std::iter::once((rows, vec![kept])).collect()
}

#[test]
fn a_restore_is_one_step_with_its_lines_and_its_cells() {
    let version = version();
    for kept in [below_row_1(), KeptLinesOfSheets::default()] {
        let mut workbook = self::version();
        make(&mut workbook, INSERT_ROW_1);
        write(&mut workbook, "Data!A1:B1", r#"[["new",7]]"#);
        let later = shown(&workbook);

        let result = workbook.restore(&version, &kept, &UndoOptions::default());

        assert_eq!(result.status, EditStatus::Changed, "{result:?}");
        assert_eq!(shown(&workbook), ["1", "2", "3", "4"]);
        assert_eq!(
            restore(&mut workbook, &version).status,
            EditStatus::Unchanged
        );
        assert_eq!(workbook.undo(&UndoOptions::default()).problems, []);
        assert_eq!(shown(&workbook), later);
        assert_eq!(workbook.redo(&UndoOptions::default()).problems, []);
        assert_eq!(shown(&workbook), ["1", "2", "3", "4"]);
    }
}

/// Nothing of it is made then, also not the cells beside it.
#[test]
fn a_closed_cell_that_differs_stops_the_whole_restore() {
    let version = version();
    let mut workbook = self::version();
    write(&mut workbook, "Data!A1", "[[9]]");
    write(&mut workbook, "Data!B2", "[[9]]");
    // In both versions, so that only the cell decides.
    let range = r#"{"id":"r1","areas":["B2"]}"#;
    protect(&mut workbook, range);
    let mut version_with_range = version;
    protect(&mut version_with_range, range);

    let result = restore(&mut workbook, &version_with_range);

    assert_eq!(result.status, EditStatus::Refused);
    assert_eq!(codes(&result), [ProblemCode::Protected]);
    assert_eq!(shown(&workbook), ["9", "2", "3", "9"]);

    write_as_other(&mut workbook, (1, 1), Content::Number(4.0));
    assert_eq!(
        restore(&mut workbook, &version_with_range).status,
        EditStatus::Changed
    );
    assert_eq!(shown(&workbook), ["1", "2", "3", "4"]);
}

/// Without the refusal, somebody would take what stays for the older version.
#[test]
fn what_cannot_come_back_yet_is_refused_by_name() {
    let version = version();
    let mut with_note = self::version();
    let note = r#"[{"type":"note","sheetId":"s1","put":{"id":"n1","cell":"A1","text":"later"}}]"#;
    let answer = with_note.store.change_objects(note);
    assert!(!answer.contains("\"code\""), "{answer}");
    write(&mut with_note, "Data!A1", "[[9]]");
    let mut renamed = self::version();
    renamed.store.set_sheet_name(0, "s1", "Other");

    for (mut workbook, name, first_cell) in [(with_note, "note", "9"), (renamed, "names", "1")] {
        let result = restore(&mut workbook, &version);

        assert_eq!(result.status, EditStatus::Refused, "{name}");
        assert_eq!(codes(&result), [ProblemCode::EditNotSupported], "{name}");
        assert!(result.problems[0].message.contains(name), "{result:?}");
        assert_eq!(shown(&workbook)[0], first_cell, "{name}");
    }
}

/// Its own cells follow from it, so they are neither compared nor written.
#[test]
fn a_changed_number_goes_back_beside_a_pivot_that_reads_it() {
    let workbook = |number: f64, has_pivot: bool| {
        let (mut store, source, output) = fixture(12);
        store.set_sheet_name(source, "s1", "Data");
        store.set_sheet_name(output, "s2", "Report");
        store.set_number(source, 1, 2, number, 0);
        if has_pivot {
            make_fixture_pivot(&mut store, source, output);
        }
        store.commit_sources();
        Workbook::new(store)
    };
    let report = |workbook: &Workbook| -> Vec<String> {
        let places = (0..12).flat_map(|row| (0..8).map(move |column| (row, column)));
        places
            .map(|(row, column)| {
                let cell = workbook.store().get_cell(1, row, column);
                format!("{:?} {}", cell.string(), cell.num())
            })
            .collect()
    };
    let version = workbook(5.0, true);
    let mut now = workbook(500.0, true);

    let result = restore(&mut now, &version);

    assert_eq!(result.status, EditStatus::Changed, "{result:?}");
    assert_eq!(report(&now), report(&version));

    let mut without = workbook(500.0, false);
    let refused = restore(&mut without, &version);
    assert_eq!(refused.status, EditStatus::Refused);
    assert!(refused.problems[0].message.contains("pivot"), "{refused:?}");
}

#[test]
fn a_table_that_was_removed_comes_back_and_goes_with_the_undo() {
    let version = with_table();
    let mut workbook = with_table();
    let remove = r#"[{"type":"table","sheetId":"s1","remove":"t1"}]"#;
    let answer = workbook.store.change_objects(remove);
    assert!(!answer.contains("\"code\""), "{answer}");
    let tables = |workbook: &Workbook| format!("{:?}", workbook.store.sheet_objects(0, "table"));
    let without = tables(&workbook);

    assert_eq!(restore(&mut workbook, &version).status, EditStatus::Changed);
    assert_eq!(tables(&workbook), tables(&version));
    workbook.undo(&UndoOptions::default());
    assert_eq!(tables(&workbook), without);
}
