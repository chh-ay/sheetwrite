//! Undo after somebody else has changed tabs and settings.

use sheetwrite_document::{
    from_json, CellChange, Change, DocumentChanges, EditStatus, ProblemCode, RowSettings, SheetId,
    SheetName, TabChange, UndoOptions,
};

use super::{block, cells, codes, empty, make, protect, write, write_as_other, Content};
use crate::workbook::Workbook;

/// "Data" and "Plan", which has a 7 in its first cell.
fn with_plan() -> Workbook {
    let mut workbook = empty();
    let store = workbook.store_for_old_calls();
    let plan = store.add_sheet(4, 8);
    store.set_sheet_name(plan, "s2", "Plan");
    store.set_number(plan, 0, 0, 7.0, 0);
    workbook
}

fn as_other(workbook: &mut Workbook, changes: DocumentChanges) {
    let made = workbook.make_confirmed(vec![Change::Document(changes)]);
    assert!(made.is_ok(), "{made:?}");
}

fn tabs_as_other(workbook: &mut Workbook, change: TabChange) {
    let changes = DocumentChanges {
        tabs: vec![change],
        ..DocumentChanges::default()
    };
    as_other(workbook, changes);
}

fn rename_as_other(workbook: &mut Workbook, sheet_id: SheetId, new_name: &str) {
    let name = SheetName::new(new_name).unwrap();
    tabs_as_other(workbook, TabChange::Rename { sheet_id, name });
}

/// `rows` is the settings of the row with this index, in JSON.
fn set_row_as_other(workbook: &mut Workbook, index: u32, settings: &str) {
    let changes = format!(
        r#"[{{"type":"settings","sheetId":"s1","put":{{"rows":[
            {{"firstIndex":{index},"lastIndex":{index},"settings":{settings}}}]}}}}]"#
    );
    as_other(workbook, from_json(&changes).unwrap());
}

fn rename(workbook: &mut Workbook, from: &str, to: &str) {
    let edit = format!(
        r#"{{"action":"updateSheetSettings","sheetName":"{from}","settings":{{"name":"{to}"}}}}"#
    );
    make(workbook, &edit);
}

fn place(workbook: &mut Workbook, name: &str, index: usize) {
    let edit = format!(
        r#"{{"action":"updateSheetSettings","sheetName":"{name}","settings":{{"tabIndex":{index}}}}}"#
    );
    make(workbook, &edit);
}

fn names(workbook: &Workbook) -> Vec<&str> {
    let tabs = workbook.store().document().tabs().as_slice().iter();
    tabs.map(|tab| tab.name.as_str()).collect()
}

fn id_of(workbook: &Workbook, name: &str) -> SheetId {
    let mut tabs = workbook.store().document().tabs().as_slice().iter();
    let tab = tabs.find(|tab| tab.name.as_str() == name);
    tab.unwrap().sheet_id.clone()
}

fn row(workbook: &Workbook, index: u32) -> RowSettings {
    let settings = workbook
        .store()
        .document()
        .settings(&id_of(workbook, "Data"));
    let own = settings.and_then(|all| all.rows.get(index).cloned());
    own.unwrap_or_default()
}

fn formula_in_a1(workbook: &Workbook) -> Option<String> {
    workbook.store().formula_source(0, 0, 0)
}

fn undo(workbook: &mut Workbook) -> EditStatus {
    workbook.undo(&UndoOptions::default()).status
}

fn redo(workbook: &mut Workbook) -> EditStatus {
    workbook.redo(&UndoOptions::default()).status
}

#[test]
fn an_answer_names_the_sheets_whose_settings_changed_or_moved() {
    let mut workbook = with_plan();
    let (data, plan) = (id_of(&workbook, "Data"), id_of(&workbook, "Plan"));
    let insert = r#"{"action":"insertCells","target":"Data!1:1"}"#;
    assert!(make(&mut workbook, insert).changed_settings.is_empty());
    assert!(write(&mut workbook, "Data!A1", "[[5]]")
        .changed_settings
        .is_empty());

    let only_data = [data];
    let height = r#"{"action":"setRowLayout","target":"Data!3:3","heightInPixels":40}"#;
    assert_eq!(make(&mut workbook, height).changed_settings, only_data);
    assert_eq!(make(&mut workbook, insert).changed_settings, only_data);

    let options = UndoOptions::default();
    for _ in 0..2 {
        assert_eq!(workbook.undo(&options).changed_settings, only_data);
        assert_eq!(workbook.undo(&options).changed_settings, only_data);
        assert_eq!(workbook.redo(&options).changed_settings, only_data);
        assert_eq!(workbook.redo(&options).changed_settings, only_data);
    }

    let freeze =
        r#"{"action":"updateSheetSettings","sheetName":"Plan","settings":{"frozenRowCount":1}}"#;
    let frozen = make(&mut workbook, freeze).changed_settings;
    assert_eq!(frozen, std::slice::from_ref(&plan));
    let remove = r#"{"action":"removeSheet","sheetName":"Plan"}"#;
    assert!(make(&mut workbook, remove).changed_settings.is_empty());
    let back = workbook.undo(&options);
    assert_eq!(back.changed_settings, [plan]);
    assert!(back.to_json(None).contains(r#""changedSettings":["s2"]"#));

    let add = r#"{"action":"addSheet","sheetName":"New","settings":{"frozenRowCount":1}}"#;
    let added = make(&mut workbook, add).changed_settings;
    assert_eq!(added, [id_of(&workbook, "New")]);
}

#[test]
fn a_column_that_somebody_else_has_named_since_keeps_their_name() {
    let mut workbook = empty();
    let edit = |name: &str| {
        format!(r#"{{"action":"setColumnLayout","target":"Data!B:B","name":"{name}"}}"#)
    };
    make(&mut workbook, &edit("price"));
    make(&mut workbook, &edit("cost"));

    // Sent before my second name arrived there, so it doesn't know that one.
    let theirs = r#"[{"type":"settings","sheetId":"s1","put":{"columnNames":[
        {"put":{"name":"stock","column":"B"}}]}}]"#;
    as_other(&mut workbook, from_json(theirs).unwrap());

    for _ in 0..2 {
        undo(&mut workbook);
        let data = id_of(&workbook, "Data");
        let settings = workbook.store().document().settings(&data).unwrap();
        let names = settings.column_names.as_slice();
        assert_eq!(names.len(), 1);
        assert_eq!(names[0].name.as_str(), "stock");
    }
}

/// The name stays theirs, and the formula that comes back means the same sheet.
#[test]
fn a_formula_that_comes_back_names_a_renamed_sheet_as_it_is_called_now() {
    for renames_it_too in [false, true] {
        let mut workbook = with_plan();
        write(&mut workbook, "Data!A1", r#"[[{"formula":"=Plan!A1"}]]"#);
        write(&mut workbook, "Data!A1", "[[1]]");
        if renames_it_too {
            rename(&mut workbook, "Plan", "Budget");
        }
        rename_as_other(&mut workbook, SheetId::new("s2").unwrap(), "O'Neil");

        if renames_it_too {
            assert_eq!(undo(&mut workbook), EditStatus::Unchanged);
            assert_eq!(formula_in_a1(&workbook), None);
        }
        assert_eq!(undo(&mut workbook), EditStatus::Changed);

        assert_eq!(formula_in_a1(&workbook).unwrap(), "='O''Neil'!A1");
        assert_eq!(
            workbook.store().get_cell(0, 0, 0).num().to_bits(),
            7_f64.to_bits()
        );
        assert_eq!(names(&workbook), ["Data", "O'Neil"]);
    }
}

#[test]
fn a_formula_that_a_redo_writes_names_a_renamed_sheet_as_it_is_called_now() {
    let mut workbook = with_plan();
    write(&mut workbook, "Data!A1", r#"[[{"formula":"=Plan!A1"}]]"#);
    undo(&mut workbook);

    rename_as_other(&mut workbook, SheetId::new("s2").unwrap(), "Budget");

    assert_eq!(redo(&mut workbook), EditStatus::Changed);
    assert_eq!(formula_in_a1(&workbook).unwrap(), "=Budget!A1");
}

/// My rename lies between the two, so the older step knows the sheet by its first name.
#[test]
fn an_own_rename_is_undone_and_done_again() {
    let mut workbook = with_plan();
    write(&mut workbook, "Data!A1", r#"[[{"formula":"=Plan!A1"}]]"#);
    write(&mut workbook, "Data!A1", "[[1]]");
    rename(&mut workbook, "Plan", "Budget");

    assert_eq!(undo(&mut workbook), EditStatus::Changed);
    assert_eq!(names(&workbook), ["Data", "Plan"]);
    undo(&mut workbook);
    assert_eq!(formula_in_a1(&workbook).unwrap(), "=Plan!A1");

    redo(&mut workbook);
    assert_eq!(redo(&mut workbook), EditStatus::Changed);
    assert_eq!(names(&workbook), ["Data", "Budget"]);
}

/// Height is theirs now, and hiding the row is still mine.
#[test]
fn an_undo_leaves_the_height_that_somebody_else_set() {
    let mut workbook = empty();
    let mine = r#"{"action":"setRowLayout","target":"Data!2:3","heightInPixels":40,"hidden":true}"#;
    make(&mut workbook, mine);
    let theirs = r#"{"height":{"points":60,"source":"set"}}"#;
    set_row_as_other(&mut workbook, 1, theirs);

    assert_eq!(undo(&mut workbook), EditStatus::Changed);

    let height = row(&workbook, 1).height.unwrap().points.get();
    assert_eq!(height.to_bits(), 60_f64.to_bits());
    assert!(!row(&workbook, 1).is_hidden);
    assert_eq!(row(&workbook, 2), RowSettings::default());
}

/// They set the row that is the third one after my insertion, and the second one before it.
#[test]
fn a_setting_of_somebody_else_moves_with_the_row_that_an_undo_takes_away() {
    let mut workbook = empty();
    make(
        &mut workbook,
        r#"{"action":"setRowLayout","target":"Data!2:3","heightInPixels":40}"#,
    );
    make(
        &mut workbook,
        r#"{"action":"insertCells","target":"Data!1:1"}"#,
    );
    let theirs = r#"{"height":{"points":60,"source":"set"}}"#;
    set_row_as_other(&mut workbook, 2, theirs);

    undo(&mut workbook);
    assert_eq!(undo(&mut workbook), EditStatus::Changed);

    let height = row(&workbook, 1).height.unwrap().points.get();
    assert_eq!(height.to_bits(), 60_f64.to_bits());
    assert_eq!(row(&workbook, 2), RowSettings::default());
}

#[test]
fn a_sheet_that_somebody_else_uses_is_not_taken_away_again() {
    let mut workbook = empty();
    make(&mut workbook, r#"{"action":"addSheet","sheetName":"New"}"#);
    let sheet = id_of(&workbook, "New");
    let Change::Cells(CellChange::Block { cells, .. }) =
        cells((0, 0), block(1, 1, &[Content::Number(5.0)], None))
    else {
        panic!("cells");
    };
    let theirs = Change::from(CellChange::Block { sheet, cells });
    workbook.make_confirmed(vec![theirs]).unwrap();

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Refused);
    assert_eq!(codes(&undone), [ProblemCode::ChangedByOther]);
    assert_eq!(names(&workbook), ["Data", "New"]);
}

/// Else their formula would say `#REF!` without a word.
#[test]
fn a_sheet_that_somebody_else_reads_is_not_taken_away_again() {
    let rule = r#"{"type":"conditionalFormat","sheetId":"s1","put":{"id":"f1","priority":1,"areas":["C2:C4"],"condition":{"formula":"=New!A1>C2"},"style":{"font":{"bold":true}}}}"#;
    let name_by_address = r#"{"type":"name","put":{"id":"n1","name":"Rate","target":{"cells":{"sheetId":"NEW","area":"A1"}}}}"#;
    let name_by_formula =
        r#"{"type":"name","put":{"id":"n1","name":"Rate","target":{"formula":"=New!$A$1*2"}}}"#;
    let cases = [
        ("a cell", None, Some("Data!F1")),
        ("a rule", Some(rule), Some("Data!C2:C4")),
        ("a name", Some(name_by_address), None),
        ("a name's formula", Some(name_by_formula), None),
    ];

    for (case, object, place) in cases {
        let mut workbook = empty();
        make(&mut workbook, r#"{"action":"addSheet","sheetName":"New"}"#);
        // My own formula is undone before the sheet goes, so it doesn't count.
        write(&mut workbook, "Data!B1", r#"[[{"formula":"=New!A1"}]]"#);
        if let Some(json) = object {
            let on_new = json.replace("NEW", id_of(&workbook, "New").as_str());
            as_other(&mut workbook, from_json(&format!("[{on_new}]")).unwrap());
        } else {
            write_as_other(&mut workbook, (0, 5), Content::Formula("=New!A1+1"));
        }
        assert_eq!(undo(&mut workbook), EditStatus::Changed, "{case}");

        let undone = workbook.undo(&UndoOptions::default());

        assert_eq!(undone.status, EditStatus::Refused, "{case}");
        assert_eq!(codes(&undone), [ProblemCode::ChangedByOther], "{case}");
        let named = undone.problems[0].location.as_ref();
        assert_eq!(named.map(ToString::to_string).as_deref(), place, "{case}");
        assert_eq!(names(&workbook), ["Data", "New"], "{case}");
    }
}

/// Neither a formula beside it nor one that was mine.
#[test]
fn a_sheet_that_only_i_have_read_is_taken_away_again() {
    let mut workbook = empty();
    make(&mut workbook, r#"{"action":"addSheet","sheetName":"New"}"#);
    write(&mut workbook, "Data!B1", r#"[[{"formula":"=New!A1"}]]"#);
    write_as_other(&mut workbook, (0, 5), Content::Formula("=A1+1"));

    for _ in ["my formula", "the sheet"] {
        assert_eq!(undo(&mut workbook), EditStatus::Changed);
    }

    assert_eq!(names(&workbook), ["Data"]);
}

/// Another name for its tab is nothing on the sheet.
#[test]
fn a_sheet_that_somebody_else_renamed_is_taken_away_again() {
    let mut workbook = empty();
    make(&mut workbook, r#"{"action":"addSheet","sheetName":"New"}"#);
    let sheet = id_of(&workbook, "New");
    rename_as_other(&mut workbook, sheet, "Theirs");

    assert_eq!(undo(&mut workbook), EditStatus::Changed);

    assert_eq!(names(&workbook), ["Data"]);
}

/// What I did there is gone with it, and what I did elsewhere can still be undone.
#[test]
fn steps_on_a_sheet_that_somebody_else_removed_change_nothing() {
    let mut workbook = with_plan();
    write(&mut workbook, "Data!A1", r#"[[{"formula":"=Plan!A1"}]]"#);
    write(&mut workbook, "Data!A1", "[[1]]");
    write(&mut workbook, "Plan!A1", "[[2]]");
    rename(&mut workbook, "Plan", "Budget");
    let sheet_id = SheetId::new("s2").unwrap();
    tabs_as_other(&mut workbook, TabChange::Remove { sheet_id });

    for _ in ["the new name", "the value"] {
        assert_eq!(undo(&mut workbook), EditStatus::Unchanged);
    }
    assert_eq!(undo(&mut workbook), EditStatus::Changed);

    assert_eq!(names(&workbook), ["Data"]);
    assert_eq!(formula_in_a1(&workbook).unwrap(), "=#REF!");
}

/// Its locks come back with it. They let it be removed, so they let it come back whole.
#[test]
fn a_removed_sheet_comes_back_with_its_cells_and_locks() {
    let mut workbook = with_plan();
    write(&mut workbook, "Data!A1", r#"[[{"formula":"=Plan!A1"}]]"#);
    let protection = r#"[{"type":"settings","sheetId":"s2","put":{"protection":{}}}]"#;
    as_other(&mut workbook, from_json(protection).unwrap());
    make(
        &mut workbook,
        r#"{"action":"removeSheet","sheetName":"Plan"}"#,
    );
    assert_eq!(formula_in_a1(&workbook).unwrap(), "=#REF!");

    for _ in 0..2 {
        let undone = workbook.undo(&UndoOptions::default());
        assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
        assert_eq!(formula_in_a1(&workbook).unwrap(), "=Plan!A1");
        assert_eq!(
            workbook.store().get_cell(0, 0, 0).num().to_bits(),
            7_f64.to_bits()
        );
        let named = undone
            .written_cells
            .iter()
            .all(|cells| cells.to_string().contains('!'));
        assert!(named, "{:?}", undone.written_cells);

        let redone = workbook.redo(&UndoOptions::default());
        assert_eq!(redone.status, EditStatus::Changed, "{redone:?}");
        assert_eq!(names(&workbook), ["Data"]);
    }
}

/// A1 counts its own passes.
#[test]
fn a_workbook_iterates_until_an_undo_and_again_after_a_redo() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1", r#"[[{"formula":"=A1+1"}]]"#);
    let count = |own: &Workbook| own.store().get_cell(0, 0, 0).num().to_bits();
    assert_eq!(count(&workbook), 0_f64.to_bits());

    let three = r#"{"action":"updateWorkbookSettings",
        "settings":{"iterativeCalculation":true,"maxIterations":3,"maxChange":0}}"#;
    make(&mut workbook, three);
    assert_eq!(count(&workbook), 3_f64.to_bits());

    undo(&mut workbook);
    assert_eq!(count(&workbook), 0_f64.to_bits());
    redo(&mut workbook);
    assert_eq!(count(&workbook), 3_f64.to_bits());

    let theirs = r#"[{"type":"workbookSettings","put":{"calculation":
        {"iterates":true,"maxIterations":5,"maxChange":0}}}]"#;
    as_other(&mut workbook, from_json(theirs).unwrap());
    // Nothing is left of my step. The next undo takes back the formula.
    assert_eq!(undo(&mut workbook), EditStatus::Unchanged);
    assert_eq!(undo(&mut workbook), EditStatus::Changed);
    assert_eq!(formula_in_a1(&workbook), None);
    let settings = workbook.store().document().workbook_settings();
    assert_eq!(settings.calculation.iterations_max.get(), 5);
}

/// Their sheet is called Plan now. What comes back later still means mine, and their own
/// formula means theirs.
#[test]
fn a_sheet_whose_name_is_taken_comes_back_with_a_free_one() {
    let mut workbook = with_plan();
    make(
        &mut workbook,
        r#"{"action":"addSheet","sheetName":"Theirs"}"#,
    );
    write(&mut workbook, "Theirs!A1", "[[8]]");
    write(
        &mut workbook,
        "Data!A1",
        r#"[[{"formula":"=Plan!A1+Theirs!A1"}]]"#,
    );
    write(&mut workbook, "Data!A1", "[[1]]");
    write(&mut workbook, "Data!B1", r#"[[{"formula":"=Plan!A1"}]]"#);
    make(
        &mut workbook,
        r#"{"action":"removeSheet","sheetName":"Plan"}"#,
    );
    let theirs = id_of(&workbook, "Theirs");
    rename_as_other(&mut workbook, theirs, "PLAN");

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    assert_eq!(codes(&undone), [ProblemCode::NameTaken]);
    assert_eq!(names(&workbook), ["Data", "Plan (2)", "PLAN"]);
    let b1 = workbook.store().formula_source(0, 0, 1).unwrap();
    assert_eq!(b1, "='Plan (2)'!A1");

    undo(&mut workbook);
    assert_eq!(undo(&mut workbook), EditStatus::Changed);
    assert_eq!(formula_in_a1(&workbook).unwrap(), "='Plan (2)'!A1+PLAN!A1");
    assert_eq!(
        workbook.store().get_cell(0, 0, 0).num().to_bits(),
        15_f64.to_bits()
    );
}

/// The undo can still do its other part, and says what it left.
#[test]
fn an_undo_says_which_settings_and_tabs_stay_as_somebody_else_set_them() {
    let mut workbook = with_plan();
    let both = r#"{"action":"setRowLayout","target":"Data!2:3","heightInPixels":40},
        {"action":"updateSheetSettings","sheetName":"Plan","settings":{"name":"Mine","tabIndex":0}}"#;
    make(&mut workbook, both);
    let theirs = r#"{"height":{"points":60,"source":"set"}}"#;
    set_row_as_other(&mut workbook, 1, theirs);
    rename_as_other(&mut workbook, SheetId::new("s2").unwrap(), "Theirs");

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    let messages: Vec<_> = undone.problems.iter().map(|one| &*one.message).collect();
    assert_eq!(
        messages,
        [
            "Somebody else has changed rows, columns or settings of Data since. Those stay as they are.",
            "Somebody else has changed the tab of Theirs since. That stays as it is.",
        ]
    );
    assert_eq!(names(&workbook), ["Data", "Theirs"]);
}

/// The format of a row changes the look of its cells, so its undo asks their locks too.
#[test]
fn an_undo_asks_the_locks_that_the_edit_asked() {
    let mut workbook = empty();
    let locale = r#"{"action":"setColumnLayout","target":"Data!B:B","numberLocale":"de-DE"}"#;
    make(&mut workbook, locale);
    let height = r#"{"action":"setRowLayout","target":"Data!2:2","heightInPixels":40}"#;
    make(&mut workbook, height);
    protect(&mut workbook, r#"{"id":"r1","areas":["B2"]}"#);

    assert_eq!(undo(&mut workbook), EditStatus::Changed);
    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Refused);
    assert_eq!(codes(&undone), [ProblemCode::Protected]);
}

/// They put a sheet in front of all others, so mine goes back to one place further on.
#[test]
fn a_moved_tab_goes_back_between_the_same_tabs() {
    let mut workbook = with_plan();
    make(&mut workbook, r#"{"action":"addSheet","sheetName":"Last"}"#);
    place(&mut workbook, "Last", 0);
    assert_eq!(names(&workbook), ["Last", "Data", "Plan"]);
    tabs_as_other(
        &mut workbook,
        TabChange::Move {
            sheet_id: SheetId::new("s2").unwrap(),
            place: 0,
        },
    );
    assert_eq!(names(&workbook), ["Plan", "Last", "Data"]);

    assert_eq!(undo(&mut workbook), EditStatus::Changed);
    assert_eq!(names(&workbook), ["Plan", "Data", "Last"]);
}

/// Somebody else's tab used to empty the whole list.
#[test]
fn a_change_of_tabs_leaves_the_steps_before_it() {
    let mut workbook = with_plan();
    write(&mut workbook, "Data!A1", "[[1]]");
    write_as_other(&mut workbook, (1, 1), Content::Number(3.0));
    rename_as_other(&mut workbook, SheetId::new("s2").unwrap(), "Budget");

    assert_eq!(undo(&mut workbook), EditStatus::Changed);

    assert_eq!(
        workbook.store().get_cell(0, 0, 0).num().to_bits(),
        0_f64.to_bits()
    );
}
