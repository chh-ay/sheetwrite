//! A restore beside other edits: before it, after it, by somebody else, and stopped halfway.

use sheetwrite_base::{Axis, LineShift};
use sheetwrite_document::{
    from_json, Change, DocumentChanges, EditResult, EditStatus, KeptLines, ProblemCode,
    SettingsChange, SheetId, SheetProtection, UndoOptions,
};

use super::restore::below_row_1;
use super::undo::change_row_as_other;
use super::{codes, empty, make, protect, shown, write, write_as_other, INSERT_ROW_1};
use crate::store::edits::made_changes::tests::Content;
use crate::store::edits::whole_store::whole_store;
use crate::store::CellStore;
use crate::workbook::{KeptLinesOfSheets, Workbook};

fn numbers(values: &str) -> Workbook {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1:B2", values);
    workbook
}

fn restore(workbook: &mut Workbook, version: &Workbook, kept: &KeptLinesOfSheets) -> EditResult {
    workbook.restore(version, kept, &UndoOptions::default())
}

fn without_hint(workbook: &mut Workbook, version: &Workbook) -> EditResult {
    restore(workbook, version, &KeptLinesOfSheets::default())
}

fn set(workbook: &mut Workbook, settings: SettingsChange) {
    let of_sheet = DocumentChanges {
        settings: vec![(SheetId::new("s1").unwrap(), settings)],
        ..DocumentChanges::default()
    };
    workbook
        .make_confirmed(vec![Change::Document(of_sheet)])
        .unwrap();
}

/// The person can't see that rows went and came again.
#[test]
fn a_restore_that_stops_after_its_lines_moved_changes_nothing() {
    let closed = r#"{"id":"r1","areas":["B1:B8"]}"#;
    let with_range = |values: &str| {
        let mut workbook = numbers(values);
        protect(&mut workbook, closed);
        workbook
    };
    let version = with_range("[[1,2],[3,4]]");
    // The inserted row moves the numbers, and one closed cell differs.
    let mut workbook = with_range("[[1,2],[3,9]]");
    let note = r#"[{"type":"note","sheetId":"s1","put":{"id":"n1","cell":"A1","text":"new"}}]"#;
    let mut with_note = numbers("[[1,2],[3,4]]");
    let answer = with_note.store.change_objects(note);
    assert!(!answer.contains("\"code\""), "{answer}");
    let plain = numbers("[[1,2],[3,4]]");

    for (workbook, version, code) in [
        (&mut workbook, &version, ProblemCode::Protected),
        (&mut with_note, &plain, ProblemCode::EditNotSupported),
    ] {
        change_row_as_other(workbook, 0, LineShift::Insert);
        let (before, could_undo) = (whole_store(workbook.store()), workbook.can_undo());

        let result = restore(workbook, version, &below_row_1());

        assert_eq!(result.status, EditStatus::Refused, "{result:?}");
        assert_eq!(codes(&result), [code]);
        assert_eq!(result.written_cells, []);
        assert_eq!(whole_store(workbook.store()), before);
        assert_eq!(workbook.can_undo(), could_undo);
    }
}

/// The row that came since stands in the middle of both, and leaves them shorter when it goes.
#[test]
fn what_reaches_over_an_inserted_row_is_whole_again_after_the_undo() {
    let version = || {
        let mut workbook = numbers("[[1,2],[3,4]]");
        write(&mut workbook, "Data!D1", r#"[[{"formula":"=SUM(A1:A2)"}]]"#);
        let merge = r#"[{"type":"merge","sheetId":"s1","put":{"id":"m1","area":"C1:C2"}}]"#;
        let answer = workbook.store.change_objects(merge);
        assert!(!answer.contains("\"code\""), "{answer}");
        workbook
    };
    let older = version();
    let mut workbook = version();
    let between = r#"{"action":"insertCells","target":"Data!2:2"}"#;
    make(&mut workbook, between);
    write(&mut workbook, "Data!A2", "[[5]]");
    let sum = |workbook: &Workbook| {
        let store = workbook.store();
        (store.formula_source(0, 0, 3), store.get_cell(0, 0, 3).num())
    };
    let (before, sum_before) = (whole_store(workbook.store()), sum(&workbook));
    let kept = |first, count, earlier| KeptLines {
        first,
        count,
        earlier_first: Some(earlier),
    };
    let rows = (SheetId::new("s1").unwrap(), Axis::Row);
    let hint = std::iter::once((rows, vec![kept(0, 1, 0), kept(2, 7, 1)])).collect();

    let result = restore(&mut workbook, &older, &hint);

    assert_eq!(result.status, EditStatus::Changed, "{result:?}");
    assert_eq!(sum(&workbook), sum(&older));
    assert_eq!(merge(&workbook), merge(&older));
    assert_eq!(workbook.undo(&UndoOptions::default()).problems, []);
    assert_eq!(sum(&workbook), sum_before);
    assert_eq!(whole_store(workbook.store()), before);
    assert_eq!(workbook.redo(&UndoOptions::default()).problems, []);
    assert_eq!(sum(&workbook), sum(&older));
}

fn merge(workbook: &Workbook) -> Vec<String> {
    let mut lines = whole_store(workbook.store());
    lines.retain(|line| line.contains("m1"));
    assert!(!lines.is_empty());
    lines
}

#[test]
fn the_undo_of_a_restore_finds_its_rows_below_somebody_elses() {
    let version = numbers("[[1,2],[3,4]]");
    let mut workbook = numbers("[[1,2],[3,9]]");
    make(&mut workbook, INSERT_ROW_1);
    write(&mut workbook, "Data!A1", "[[7]]");
    let result = restore(&mut workbook, &version, &below_row_1());
    assert_eq!(result.status, EditStatus::Changed, "{result:?}");
    change_row_as_other(&mut workbook, 0, LineShift::Insert);
    assert_eq!(shown(&workbook), ["", "", "1", "2"]);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.problems, []);
    let column = |column| {
        let store = workbook.store();
        [0, 1, 2, 3].map(|row| store.get_cell(0, row, column).num())
    };
    // Which of the two new rows is on top is nobody's to say.
    let mut top = column(0);
    top[..2].sort_by(f64::total_cmp);
    assert_eq!(top, [0.0, 7.0, 1.0, 3.0]);
    assert_eq!(column(1), [0.0, 0.0, 2.0, 9.0]);
}

#[test]
fn a_column_that_came_since_goes_and_comes_back() {
    let version = numbers("[[1,2],[3,4]]");
    let mut workbook = numbers("[[1,2],[3,4]]");
    make(
        &mut workbook,
        r#"{"action":"insertCells","target":"Data!A:A"}"#,
    );
    write(&mut workbook, "Data!A1", "[[7]]");
    let later = shown(&workbook);
    let kept = KeptLines {
        first: 1,
        count: 3,
        earlier_first: Some(0),
    };
    let columns = (SheetId::new("s1").unwrap(), Axis::Column);
    let hint = std::iter::once((columns, vec![kept])).collect();

    let result = restore(&mut workbook, &version, &hint);

    assert_eq!(result.status, EditStatus::Changed, "{result:?}");
    // Column A goes as a column, so no cell is written.
    assert_eq!(result.written_cells, []);
    assert_eq!(shown(&workbook), ["1", "2", "3", "4"]);
    workbook.undo(&UndoOptions::default());
    assert_eq!(shown(&workbook), later);
    workbook.redo(&UndoOptions::default());
    assert_eq!(shown(&workbook), ["1", "2", "3", "4"]);
}

#[test]
fn a_spill_comes_back_and_goes_again() {
    let spill = r#"[[{"formula":"=SEQUENCE(2)+4"}]]"#;
    let with_spill = || {
        let mut workbook = empty();
        write(&mut workbook, "Data!A1", spill);
        workbook
    };
    let with_numbers = || {
        let mut workbook = empty();
        write(&mut workbook, "Data!A1:A2", "[[1],[2]]");
        workbook
    };
    for (version, mut workbook) in [
        (with_spill(), with_numbers()),
        (with_numbers(), with_spill()),
    ] {
        let later = shown(&workbook);

        let result = without_hint(&mut workbook, &version);

        assert_eq!(result.status, EditStatus::Changed, "{result:?}");
        assert_eq!(shown(&workbook), shown(&version));
        assert_eq!(
            without_hint(&mut workbook, &version).status,
            EditStatus::Unchanged
        );
        assert_eq!(workbook.undo(&UndoOptions::default()).problems, []);
        assert_eq!(shown(&workbook), later);
        assert_eq!(workbook.redo(&UndoOptions::default()).problems, []);
        assert_eq!(shown(&workbook), shown(&version));
    }
}

#[test]
fn the_undo_of_a_restore_keeps_what_somebody_else_wrote_since() {
    let version = numbers("[[1,2],[3,4]]");
    let restored = || {
        let mut workbook = numbers("[[9,2],[3,8]]");
        without_hint(&mut workbook, &version);
        workbook
    };

    let mut beside = restored();
    write_as_other(&mut beside, (0, 1), Content::Number(5.0));
    assert_eq!(beside.undo(&UndoOptions::default()).problems, []);
    assert_eq!(shown(&beside), ["9", "5", "3", "8"]);

    let mut over = restored();
    write_as_other(&mut over, (0, 0), Content::Number(5.0));
    let undone = over.undo(&UndoOptions::default());
    assert_eq!(codes(&undone), [ProblemCode::ChangedByOther]);
    assert_eq!(shown(&over), ["5", "2", "3", "8"]);
}

/// Theirs from before the restore goes with it, and comes back with the undo.
#[test]
fn a_restore_takes_back_what_somebody_else_wrote_since_the_version() {
    let version = numbers("[[1,2],[3,4]]");
    let mut workbook = numbers("[[1,2],[3,4]]");
    write_as_other(&mut workbook, (1, 1), Content::Number(5.0));

    let result = without_hint(&mut workbook, &version);

    assert_eq!(result.written_cells.len(), 1, "{result:?}");
    assert_eq!(shown(&workbook), ["1", "2", "3", "4"]);
    workbook.undo(&UndoOptions::default());
    assert_eq!(shown(&workbook), ["1", "2", "3", "5"]);
}

#[test]
fn two_restores_in_a_row_are_two_steps() {
    let (oldest, older) = (numbers("[[1,1],[1,1]]"), numbers("[[2,2],[2,1]]"));
    let mut workbook = numbers("[[3,3],[3,3]]");
    make(&mut workbook, INSERT_ROW_1);
    let states = [&older, &oldest].map(|version| {
        let before = shown(&workbook);
        let result = restore(&mut workbook, version, &below_row_1_once(&before));
        assert_eq!(result.status, EditStatus::Changed, "{result:?}");
        assert_eq!(shown(&workbook), shown(version));
        before
    });

    for before in states.iter().rev() {
        workbook.undo(&UndoOptions::default());
        assert_eq!(&shown(&workbook), before);
    }
    for version in [&older, &oldest] {
        workbook.redo(&UndoOptions::default());
        assert_eq!(shown(&workbook), shown(version));
    }
}

/// Only while the first row is the inserted one.
fn below_row_1_once(shown_before: &[String; 4]) -> KeptLinesOfSheets {
    if shown_before[0].is_empty() {
        below_row_1()
    } else {
        KeptLinesOfSheets::default()
    }
}

#[test]
fn a_restore_for_another_revision_changes_nothing() {
    let version = numbers("[[1,2],[3,4]]");
    let mut workbook = numbers("[[9,2],[3,4]]");
    let options = UndoOptions {
        expected_local_revision: Some(0),
        ..UndoOptions::default()
    };

    let result = workbook.restore(&version, &KeptLinesOfSheets::default(), &options);

    assert_eq!(codes(&result), [ProblemCode::WorkbookChanged]);
    assert_eq!(shown(&workbook), ["9", "2", "3", "4"]);
}

/// Neither as a row, which the sheet forbids to delete, nor cell by cell, which are all closed.
#[test]
fn a_protected_sheet_keeps_its_inserted_row() {
    let protected = |has_new_row: bool| {
        let mut workbook = numbers("[[1,2],[3,4]]");
        if has_new_row {
            make(&mut workbook, INSERT_ROW_1);
        }
        let protection: SheetProtection = from_json("{}").unwrap();
        set(
            &mut workbook,
            SettingsChange::Protection(Some(Box::new(protection))),
        );
        workbook
    };
    let version = protected(false);
    let mut workbook = protected(true);
    let before = shown(&workbook);

    for kept in [below_row_1(), KeptLinesOfSheets::default()] {
        let result = restore(&mut workbook, &version, &kept);

        assert_eq!(result.status, EditStatus::Refused, "{result:?}");
        assert_eq!(shown(&workbook), before);
    }
}

/// Its cells could differ or not: nobody knows.
#[test]
fn a_version_whose_cells_are_not_loaded_is_not_compared() {
    let loaded = numbers("[[1,2],[3,4]]");
    let unloaded = || {
        let mut store = CellStore::new();
        let sheet = store.new_paged_sheet(8, 4, 0, 1 << 20, 0).unwrap();
        store.set_sheet_name(sheet, "s1", "Data");
        Workbook::new(store)
    };

    let result = without_hint(&mut numbers("[[1,2],[3,4]]"), &unloaded());
    assert_eq!(codes(&result), [ProblemCode::NotLoaded], "{result:?}");
    let result = without_hint(&mut unloaded(), &loaded);
    assert_eq!(codes(&result), [ProblemCode::NotLoaded], "{result:?}");
}

/// Each differs in one thing only, and the cells are equal.
#[test]
fn every_other_difference_is_refused_by_name() {
    type Differ = fn(&mut Workbook);
    let cases: [(&str, Differ); 9] = [
        ("other sheets", |workbook| {
            let sheet = workbook.store.add_sheet(2, 2);
            workbook.store.set_sheet_name(sheet, "s2", "New");
        }),
        ("settings of rows", |workbook| {
            let width = r#"[{"firstIndex":1,"lastIndex":1,"settings":{"width":200}}]"#;
            set(workbook, SettingsChange::Columns(from_json(width).unwrap()));
        }),
        ("circular", |workbook| {
            assert!(workbook.store.set_iterative_calculation(true, 10, 0.5));
        }),
        ("without a format", |workbook| {
            let bold = r#"{"font":{"bold":true}}"#;
            workbook.store.set_plain_style(bold).unwrap();
        }),
        ("data model", |workbook| {
            let relationship = ["r", "orders", "customer", "customers", "id"];
            let model = relationship.map(String::from).to_vec();
            assert!(workbook.store.set_relationships(model, Vec::new()));
        }),
        ("data model", |workbook| {
            let columns = vec!["a".to_owned()];
            let (id, name) = ("t".to_owned(), "T".to_owned());
            workbook.store.set_stored_table(id, name, 2, columns);
        }),
        ("linked workbooks", |workbook| {
            link(workbook, 5.0);
        }),
        ("hidden rows", |workbook| {
            assert!(workbook.store.set_row_visibility(0, &[1, 1], None));
        }),
        ("definedName", |workbook| {
            let store = &mut workbook.store;
            assert!(store.set_named_range("Total", -1, 0, 0, 0, 1, 0));
        }),
    ];
    for (name, differ) in cases {
        for version_has_it in [false, true] {
            let mut with_it = numbers("[[1,2],[3,4]]");
            differ(&mut with_it);
            let mut without = numbers("[[1,2],[3,4]]");
            let result = if version_has_it {
                without_hint(&mut without, &with_it)
            } else {
                without_hint(&mut with_it, &without)
            };

            assert_eq!(result.status, EditStatus::Refused, "{name} {result:?}");
            let messages: Vec<_> = result.problems.iter().map(|p| &p.message).collect();
            assert!(messages[0].contains(name), "{name}: {messages:?}");
        }
    }
}

fn link(workbook: &mut Workbook, price: f64) {
    let store = &mut workbook.store;
    let linked = store.new_external_sheet("Prices.xlsx", "Sheet1", 1, 1);
    store.set_number(linked.unwrap(), 0, 0, price, 0);
    store.commit_sources();
}
#[test]
fn equal_things_beside_the_cells_stop_nothing() {
    let filled = |first: &str| {
        let mut workbook = numbers(&format!("[[{first},2],[3,4]]"));
        link(&mut workbook, 5.0);
        let store = &mut workbook.store;
        assert!(store.set_named_range("Total", -1, 0, 0, 0, 1, 0));
        assert!(store.set_row_visibility(0, &[1, 1], None));
        assert!(store.set_iterative_calculation(true, 10, 0.5));
        workbook
    };
    let version = filled("1");
    let mut workbook = filled("9");

    let result = without_hint(&mut workbook, &version);

    assert_eq!(result.status, EditStatus::Changed, "{result:?}");
    assert_eq!(shown(&workbook), ["1", "2", "3", "4"]);
}
