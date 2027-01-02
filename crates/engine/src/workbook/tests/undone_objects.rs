use sheetwrite_base::{Area, Axis, LineShift, Lines, Shift};
use sheetwrite_document::{
    from_json, Change, DocumentChanges, DocumentObject, EditStatus, MoveChange, ObjectChanges,
    ObjectScope, ObjectType, ProblemCode, SheetId, Table, TableColumns, UndoOptions,
};

use super::undo::protect_sheet;
use super::{codes, empty, make, protect, skipping, write};
use crate::store::edits::confirmed_changes::changes_of;
use crate::store::edits::tests::apply;
use crate::tests::support::formula_text;
use crate::workbook::Workbook;

mod pairs_around_a_table;
mod renamed_tables;
mod their_fields;

const NOTE: &str = r#"{"id":"o","cell":"B2","text":"Old"}"#;
const LINK: &str = r#"{"id":"o","areas":["B2"],"target":{"web":"https://example.com/"}}"#;
const RULE: &str =
    r#"{"id":"o","areas":["B2:B6"],"condition":{"formula":"=$A2>1"},"alert":{"style":"stop"}}"#;

fn with(object_type: &str, object: &str) -> Workbook {
    let mut workbook = empty();
    let put = format!(r#"[{{"type":"{object_type}","sheetId":"s1","put":{object}}}]"#);
    let answer = workbook.store.bound().change_objects(&put);
    assert!(!answer.contains("\"code\""), "{answer}");
    workbook
}

fn objects(workbook: &Workbook, object_type: &str) -> String {
    workbook
        .store
        .shown()
        .sheet_objects(0, object_type)
        .unwrap()
}

fn edit_of(action: &str, object_type: &str, rest: &str) -> String {
    format!(r#"{{"action":"{action}","sheetName":"Data","type":"{object_type}",{rest}}}"#)
}

#[expect(
    clippy::too_many_lines,
    reason = "one table of edits for every kind of object"
)]
#[test]
fn edits_of_objects_are_undone_and_redone() {
    let changed_rule = r#""id":"o","object":{"condition":{"formula":"=$A2>5"}}"#;
    for (object_type, object, edit) in [
        (
            "note",
            NOTE,
            edit_of(
                "setObject",
                "note",
                r#""object":{"cell":"C3","text":"New"}"#,
            ),
        ),
        (
            "note",
            NOTE,
            edit_of("setObject", "note", r#""id":"o","object":{"text":"New"}"#),
        ),
        ("note", NOTE, edit_of("removeObject", "note", r#""id":"o""#)),
        ("link", LINK, edit_of("removeObject", "link", r#""id":"o""#)),
        (
            "link",
            LINK,
            r#"{"action":"clearCells","target":"Data!B2"}"#.to_owned(),
        ),
        (
            "validationRule",
            RULE,
            edit_of("setObject", "validationRule", changed_rule),
        ),
        (
            "validationRule",
            RULE,
            r#"{"action":"clearCells","target":"Data!B2","parts":["validationRules"]}"#.to_owned(),
        ),
        (
            "merge",
            r#"{"id":"o","area":"B2:C3"}"#,
            edit_of("removeObject", "merge", r#""id":"o""#),
        ),
        // `moved-merge-parts`: a row that lands inside takes the merge apart in Excel.
        (
            "merge",
            r#"{"id":"o","area":"B2:C3"}"#,
            r#"{"action":"moveCells","source":"Data!6:6","startCell":"Data!A3","destinationMode":"insert"}"#
                .to_owned(),
        ),
        (
            "protectedRange",
            r#"{"id":"o","areas":["B2"]}"#,
            edit_of("removeObject", "protectedRange", r#""id":"o""#),
        ),
        (
            "name",
            r#"{"id":"o","name":"Whole","target":{"cells":{"sheetId":"s1","area":"B:B"}}}"#,
            r#"{"action":"deleteCells","target":"Data!B:C"}"#.to_owned(),
        ),
        (
            "name",
            r#"{"id":"o","name":"Total","target":{"cells":{"sheetId":"s1","area":"A1:A3"}}}"#,
            r#"{"action":"deleteCells","target":"Data!1:1"}"#.to_owned(),
        ),
        (
            "name",
            r#"{"id":"o","name":"Far","target":{"cells":{"sheetId":"s1","area":"A5:D86"}}}"#,
            r#"{"action":"deleteCells","target":"Data!C:E"}"#.to_owned(),
        ),
        (
            "name",
            r#"{"id":"o","name":"Far","target":{"cells":{"sheetId":"s1","area":"A10:D91"}}}"#,
            r#"{"action":"moveCells","source":"Data!10:11","startCell":"Data!A4","destinationMode":"insert"}"#
                .to_owned(),
        ),
        (
            "protectedRange",
            r#"{"id":"o","areas":["B2"]}"#,
            edit_of("setObject", "protectedRange", r#""object":{"areas":["C3"]}"#),
        ),
    ] {
        let mut workbook = with(object_type, object);
        let before = objects(&workbook, object_type);
        let made = make(&mut workbook, &edit);
        assert!(!made.changed_objects.is_empty(), "{edit}");
        let after = objects(&workbook, object_type);
        assert_ne!(after, before, "{edit}");

        for _ in 0..2 {
            let undone = workbook.undo(&UndoOptions::default());
            assert_eq!(undone.status, EditStatus::Changed, "{edit}: {undone:?}");
            assert!(!undone.changed_objects.is_empty(), "{edit}");
            assert_eq!(objects(&workbook, object_type), before, "{edit}");

            let redone = workbook.redo(&UndoOptions::default());
            assert_eq!(redone.status, EditStatus::Changed, "{edit}: {redone:?}");
            assert_eq!(objects(&workbook, object_type), after, "{edit}");
        }
    }
}

/// The last edit of each list splits a piece off one rule and joins it with another one.
#[test]
fn a_redo_joins_the_rules_that_the_edit_had_joined() {
    let rule = |areas: &str| {
        edit_of(
            "setObject",
            "validationRule",
            &format!(
                r#""object":{{"areas":["{areas}"],"condition":{{"formula":"=A1<2"}},"alert":{{"style":"stop"}}}}"#
            ),
        )
    };
    let insert = r#"{"action":"insertCells","target":"Data!2:2"}"#.to_owned();
    // The content of B3 goes to B2, and F7 reads it there.
    let merge = r#"{"action":"mergeCells","target":"Data!B2:D4"}"#.to_owned();
    let cut = r#"{"action":"moveCells","source":"Data!D3:D4","startCell":"Data!C6"}"#.to_owned();
    let delete = r#"{"action":"deleteCells","target":"Data!3:3"}"#.to_owned();

    for edits in [[rule("E5:G6"), insert, merge], [rule("B2:D4"), cut, delete]] {
        let mut workbook = empty();
        write(&mut workbook, "Data!B2", "1");
        for edit in &edits {
            make(&mut workbook, edit);
        }
        let after = objects(&workbook, "validationRule");

        for _ in 0..2 {
            for _ in &edits {
                workbook.undo(&UndoOptions::default());
            }
            assert_eq!(objects(&workbook, "validationRule"), "[]", "{edits:?}");
            for _ in &edits {
                workbook.redo(&UndoOptions::default());
            }
            assert_eq!(objects(&workbook, "validationRule"), after, "{edits:?}");
        }
    }
}

/// The name is the same before and after the edit, but not between its two parts.
#[test]
fn a_name_that_an_edit_changes_and_changes_back_stays_right() {
    let name = r#"{"id":"o","name":"Total","target":{"cells":{"sheetId":"s1","area":"A1:A3"}}}"#;
    let edits = r#"{"action":"deleteCells","target":"Data!1:1"},
        {"action":"setObject","sheetName":"Data","type":"name","id":"o","object":{"target":{"cells":{"sheetId":"s1","area":"A1:A3"}}}}"#;
    let mut workbook = with("name", name);
    let before = objects(&workbook, "name");
    make(&mut workbook, edits);
    assert_eq!(objects(&workbook, "name"), before);

    for _ in 0..2 {
        workbook.undo(&UndoOptions::default());
        assert_eq!(objects(&workbook, "name"), before, "undone");
        workbook.redo(&UndoOptions::default());
        assert_eq!(objects(&workbook, "name"), before, "redone");
    }
}

/// Somebody closes a cell after the edit.
#[test]
fn an_undo_asks_the_locks_of_the_cells_that_it_gives_to_an_object() {
    let clear = r#"{"action":"clearCells","target":"Data!B4","parts":["validationRules"]}"#;
    let remove = edit_of("removeObject", "validationRule", r#""id":"o""#);
    let change = edit_of(
        "setObject",
        "validationRule",
        r#""id":"o","object":{"condition":{"formula":"=$A2>5"}}"#,
    );

    for (edit, closed, status) in [
        (clear, "B4", EditStatus::Unchanged),
        // The rule had this cell all the time.
        (clear, "B5", EditStatus::Changed),
        (remove.as_str(), "B5", EditStatus::Unchanged),
        (change.as_str(), "B5", EditStatus::Unchanged),
    ] {
        let mut workbook = with("validationRule", RULE);
        make(&mut workbook, edit);
        let after = objects(&workbook, "validationRule");
        protect(
            &mut workbook,
            &format!(r#"{{"id":"r","areas":["{closed}"]}}"#),
        );

        let undone = workbook.undo(&skipping());

        assert_eq!(undone.status, status, "{edit} with {closed}: {undone:?}");
        if status == EditStatus::Unchanged {
            assert_eq!(codes(&undone), [ProblemCode::Protected], "{edit}");
            assert_eq!(objects(&workbook, "validationRule"), after, "{edit}");
        }
    }
}

/// The step is still there, but the protection that somebody else has set since refuses it.
#[test]
fn nothing_comes_back_on_a_sheet_that_was_protected_since() {
    for (object_type, object) in [("note", NOTE), ("link", LINK), ("validationRule", RULE)] {
        let mut workbook = with(object_type, object);
        make(
            &mut workbook,
            &edit_of("removeObject", object_type, r#""id":"o""#),
        );
        protect_sheet(&mut workbook);

        let undone = workbook.undo(&UndoOptions::default());

        assert_eq!(undone.status, EditStatus::Refused, "{object_type}");
        assert_eq!(
            codes(&undone),
            [ProblemCode::ProtectedSheet],
            "{object_type}"
        );
        assert_eq!(objects(&workbook, object_type), "[]", "{object_type}");
    }
}

/// Its lock closes the range against everyone without the permission, but not the way back.
#[test]
fn a_person_can_undo_the_lock_that_shuts_them_out() {
    let mut workbook = empty();
    let lock = r#""object":{"areas":["A1:A2"],"permission":"boss"}"#;
    make(&mut workbook, &edit_of("setObject", "protectedRange", lock));

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    assert_eq!(objects(&workbook, "protectedRange"), "[]");
}

/// The object isn't part of the move that stands behind it in the step.
#[test]
fn an_object_beside_a_move_is_asked_for_itself() {
    let edits = format!(
        r#"{},{{"action":"insertCells","target":"Data!1:1"}}"#,
        edit_of("removeObject", "link", r#""id":"o""#)
    );
    let mut workbook = with("link", LINK);
    make(&mut workbook, &edits);
    protect(&mut workbook, r#"{"id":"r","areas":["B3"]}"#);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(codes(&undone), [ProblemCode::Protected]);
    assert_eq!(objects(&workbook, "link"), "[]");
}

#[test]
fn objects_that_only_followed_a_move_ask_nothing() {
    let mut workbook = with("note", NOTE);
    let before = objects(&workbook, "note");
    write(&mut workbook, "Data!A1", "1");
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!2:2"}"#,
    );
    assert_eq!(objects(&workbook, "note"), "[]");

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    assert_eq!(objects(&workbook, "note"), before);
}

/// A kind of object with two edits of mine and one of somebody else, who changes another field.
struct Kind {
    object_type: &'static str,
    object: &'static str,
    mine: String,
    mine_again: String,
    /// `None` for a kind with a single field.
    theirs: Option<String>,
}

#[expect(clippy::too_many_lines, reason = "one table of object kinds")]
fn kinds() -> Vec<Kind> {
    let field = |object_type: &str, object: &str| {
        edit_of(
            "setObject",
            object_type,
            &format!(r#""id":"o","object":{object}"#),
        )
    };
    let of = |object_type, object, [mine, again, theirs]: [&str; 3]| Kind {
        object_type,
        object,
        mine: field(object_type, mine),
        mine_again: field(object_type, again),
        theirs: Some(field(object_type, theirs)),
    };
    vec![
        of(
            "note",
            NOTE,
            [
                r#"{"text":"Mine"}"#,
                r#"{"text":"Again"}"#,
                r#"{"cell":"C5"}"#,
            ],
        ),
        of(
            "link",
            LINK,
            [
                r#"{"target":{"web":"https://example.com/mine"}}"#,
                r#"{"target":{"web":"https://example.com/again"}}"#,
                r#"{"areas":["C5"]}"#,
            ],
        ),
        of(
            "validationRule",
            RULE,
            [
                r#"{"alert":{"style":"warning"}}"#,
                r#"{"alert":{"style":"information"}}"#,
                r#"{"condition":{"formula":"=$A2>9"}}"#,
            ],
        ),
        of(
            "conditionalFormat",
            r#"{"id":"o","areas":["B2:B6"],"priority":1,"condition":{"formula":"=$A2>1"}}"#,
            [
                r#"{"condition":{"formula":"=$A2>5"}}"#,
                r#"{"condition":{"formula":"=$A2>7"}}"#,
                r#"{"stop":true}"#,
            ],
        ),
        of(
            "protectedRange",
            r#"{"id":"o","areas":["B2:B6"]}"#,
            [
                r#"{"lockedWhen":"=$A2>5"}"#,
                r#"{"lockedWhen":"=$A2>7"}"#,
                r#"{"label":"Theirs"}"#,
            ],
        ),
        of(
            "name",
            r#"{"id":"o","name":"Total","target":{"cells":{"sheetId":"s1","area":"B2:B6"}}}"#,
            [
                r#"{"target":{"cells":{"sheetId":"s1","area":"B2:C6"}}}"#,
                r#"{"target":{"cells":{"sheetId":"s1","area":"B3:B6"}}}"#,
                r#"{"comment":"Theirs"}"#,
            ],
        ),
        Kind {
            object_type: "merge",
            object: r#"{"id":"o","area":"B2:C3"}"#,
            mine: r#"{"action":"mergeCells","target":"Data!B2:D4"}"#.to_owned(),
            mine_again: r#"{"action":"mergeCells","target":"Data!B2:D5"}"#.to_owned(),
            theirs: None,
        },
    ]
}

impl Kind {
    fn workbook(&self) -> Workbook {
        with(self.object_type, self.object)
    }

    fn objects(&self, workbook: &Workbook) -> String {
        objects(workbook, self.object_type)
    }

    fn remove(&self) -> String {
        edit_of("removeObject", self.object_type, r#""id":"o""#)
    }

    /// What somebody else's `edit` sends to everyone.
    fn sent_by_other(&self, edit: &str) -> Vec<Change> {
        let mut author = self.workbook().into_store();
        let (result, made) = apply(&mut author, &format!("[{edit}]"));
        let back = made.unwrap_or_else(|| panic!("{result:?}")).changes.undo;
        let sent = author.make_undo(&back).unwrap().undo;
        changes_of(&sent)
    }

    /// The object after nothing but somebody else's `edits`.
    fn only_theirs(&self, edits: &[String]) -> String {
        let mut workbook = self.workbook();
        for edit in edits {
            workbook.make_confirmed(self.sent_by_other(edit)).unwrap();
        }
        self.objects(&workbook)
    }
}

/// What must be left is asked of a workbook that has seen nothing else.
#[test]
fn every_kind_comes_back_beside_other_edits() {
    let insert = r#"{"action":"insertCells","target":"Data!1:1"}"#.to_owned();
    let options = UndoOptions::default();
    for kind in kinds() {
        let object_type = kind.object_type;
        let (mine, again) = (&kind.mine, &kind.mine_again);
        let before = kind.objects(&kind.workbook());

        let mut twice = kind.workbook();
        make(&mut twice, &format!("{mine},{again}"));
        let after = kind.objects(&twice);
        twice.undo(&options);
        assert_eq!(
            kind.objects(&twice),
            before,
            "{object_type}: twice in one edit"
        );
        twice.redo(&options);
        assert_eq!(kind.objects(&twice), after, "{object_type}: twice, redone");

        let mut in_a_row = kind.workbook();
        make(&mut in_a_row, mine);
        let between = kind.objects(&in_a_row);
        make(&mut in_a_row, again);
        in_a_row.undo(&options);
        assert_eq!(
            kind.objects(&in_a_row),
            between,
            "{object_type}: the second undone"
        );
        in_a_row.undo(&options);
        assert_eq!(
            kind.objects(&in_a_row),
            before,
            "{object_type}: both undone"
        );
        in_a_row.redo(&options);
        assert_eq!(
            kind.objects(&in_a_row),
            between,
            "{object_type}: the first redone"
        );

        let mut stories = vec![("a row above", mine.clone(), insert.clone())];
        stories.push(("a row above, removed", kind.remove(), insert.clone()));
        if let Some(theirs) = &kind.theirs {
            stories.push(("another field", mine.clone(), theirs.clone()));
        }
        for (story, own, theirs) in stories {
            let mut workbook = kind.workbook();
            make(&mut workbook, &own);
            workbook
                .make_confirmed(kind.sent_by_other(&theirs))
                .unwrap();
            let with_mine = kind.objects(&workbook);
            workbook.undo(&options);
            let expected = kind.only_theirs(std::slice::from_ref(&theirs));
            assert_eq!(kind.objects(&workbook), expected, "{object_type}: {story}");
            workbook.redo(&options);
            assert_eq!(
                kind.objects(&workbook),
                with_mine,
                "{object_type}: {story}, redone"
            );
        }

        // Nobody's undo brings back what somebody else removed.
        let mut removed = kind.workbook();
        make(&mut removed, mine);
        if kind.theirs.is_some() {
            removed
                .make_confirmed(kind.sent_by_other(&kind.remove()))
                .unwrap();
            removed.undo(&options);
            assert_eq!(
                kind.objects(&removed),
                "[]",
                "{object_type}: removed by them"
            );
        }
    }
}

fn delete(cells: &str) -> String {
    format!(r#"{{"action":"deleteCells","target":"Data!{cells}"}}"#)
}

fn pull(cells: &str, shift: &str) -> String {
    format!(r#"{{"action":"deleteCells","target":"Data!{cells}","shift":"{shift}"}}"#)
}

fn add_objects(workbook: &mut Workbook, objects: &[&str]) {
    let answer = workbook
        .store
        .bound()
        .change_objects(&format!("[{}]", objects.join(",")));
    assert!(!answer.contains("\"code\""), "{answer}");
}

/// Undoes the edits and redoes them twice. Compares texts, results, names, and the areas and
/// columns of tables, because a shorter range gives a wrong total without any sign.
fn check_undo_and_redo(workbook: &mut Workbook, edits: &[String]) {
    let before = seen(workbook);

    make(workbook, &edits.join(","));
    let edited = seen(workbook);
    for _ in 0..2 {
        workbook.undo(&UndoOptions::default());
        assert_eq!(seen(workbook), before, "{edits:?}");
        workbook.redo(&UndoOptions::default());
        assert_eq!(seen(workbook), edited, "{edits:?}");
    }
}

/// As [`check_undo_and_redo`], with a step for each edit.
fn check_undo_and_redo_one_by_one(workbook: &mut Workbook, edits: &[String]) {
    let mut states = vec![seen(workbook)];
    for edit in edits {
        make(workbook, edit);
        states.push(seen(workbook));
    }

    for _ in 0..2 {
        for state in states.iter().rev().skip(1) {
            workbook.undo(&UndoOptions::default());
            assert_eq!(seen(workbook), *state, "undo in {edits:?}");
        }
        for state in states.iter().skip(1) {
            workbook.redo(&UndoOptions::default());
            assert_eq!(seen(workbook), *state, "redo in {edits:?}");
        }
    }
}

/// Of each cell its formula, text and number; then names and rules, and the area and the
/// columns of each table.
type Seen = (
    Vec<(String, Option<String>, f64)>,
    [Option<String>; 2],
    Vec<(Area, TableColumns)>,
);

fn seen(workbook: &Workbook) -> Seen {
    let store = workbook.store();
    let places = (0..16).flat_map(|row| (0..6).map(move |column| (row, column)));
    let cells = places.map(|(row, column)| {
        let cell = store.get_cell(0, row, column);
        (
            formula_text(store, 0, row, column),
            cell.string(),
            cell.num(),
        )
    });
    let sheet = ObjectScope::Sheet(SheetId::new("s1").unwrap());
    let objects = store.document().objects();
    let tables = objects.iter(&sheet, ObjectType::Table).map(|object| {
        let DocumentObject::Table(table) = object else {
            unreachable!("only tables were asked for");
        };
        (table.area, table.columns.clone())
    });
    let texts = ["name", "conditionalFormat"].map(|own| store.sheet_objects(0, own));
    (cells.collect(), texts, tables.collect())
}

/// #2456: 10 to 50 under a header in B and C, as plain cells and as the table `Sales`. In 0.8.1,
/// a total stayed wrong after the undo when the first or the last row was deleted.
#[test]
fn totals_read_deleted_rows_and_columns_again_after_the_undo() {
    for is_table in [false, true] {
        for deleted in [
            delete("2:2"),
            delete("4:4"),
            delete("6:6"),
            delete("5:6"),
            delete("2:6"),
            pull("A2:C2", "up"),
            pull("A4:C4", "up"),
            pull("A6:C6", "up"),
            pull("A5:C6", "up"),
            delete("B:B"),
            delete("C:C"),
        ] {
            // The cells of a table can't all go while the table stays.
            if is_table && deleted == delete("2:6") {
                continue;
            }
            let mut workbook = empty();
            let values = r#"[["Item","Count","Price"],["a",10,10],["b",20,20],["c",30,30],["d",40,40],["e",50,50]]"#;
            write(&mut workbook, "Data!A1:C6", values);
            let mut formulas = vec![
                "=SUM(B2:B6)",
                "=AVERAGE(B2:B6)",
                "=MAX(C2:C6)",
                "=A6&B6",
                "=SUM(B2:C6)",
            ];
            if is_table {
                add_objects(
                    &mut workbook,
                    &[
                        r#"{"type":"table","sheetId":"s1","put":{"id":"t1","name":"Sales","area":"A1:C6","columns":[{"id":"c1","name":"Item"},{"id":"c2","name":"Count"},{"id":"c3","name":"Price"}]}}"#,
                    ],
                );
                formulas.extend(["=SUM(Sales[Count])", "=MAX(Sales[Price])", "=ROWS(Sales)"]);
            }
            for (row, formula) in (9..).zip(formulas) {
                let content = format!(r#"{{"formula":"{formula}"}}"#);
                write(&mut workbook, &format!("Data!E{row}"), &content);
            }

            check_undo_and_redo(&mut workbook, &[deleted]);
        }
    }
}

/// `Sales` in A1:C3 with Item, Units and Price. Column E reads them from outside, and B5 stands
/// in a deleted column itself. The table has no totals row, so E5 reads no cells. E6 reads
/// Item through a name.
#[test]
fn formulas_read_a_deleted_table_column_again_after_the_undo() {
    let push = |cells: &str| {
        format!(r#"{{"action":"insertCells","target":"Data!{cells}","shift":"right"}}"#)
    };
    let name_b1 =
        |name: &str| format!(r#"{{"action":"writeCells","target":"Data!B1","values":"{name}"}}"#);
    for edits in [
        vec![delete("A:A")],
        vec![delete("B:B")],
        vec![delete("C:C")],
        vec![pull("A1:A3", "left")],
        vec![pull("B1:B3", "left")],
        vec![pull("C1:C3", "left")],
        // The whole table.
        vec![delete("A:C")],
        vec![delete("1:3")],
        vec![pull("A1:C3", "up")],
        // Several times in one edit.
        vec![delete("B:B"), delete("A:A")],
        vec![delete("A:A"), delete("A:A")],
        vec![pull("A1:A3", "left"), pull("A1:A3", "left")],
        vec![push("A1:A3"), pull("B1:B3", "left")],
        vec![push("A1:A3"), pull("B1:B3", "left"), pull("B1:B3", "left")],
        vec![push("B1:B3"), pull("C1:C3", "left")],
        vec![
            r#"{"action":"insertCells","target":"Data!B:B"}"#.to_owned(),
            delete("C:C"),
        ],
        vec![name_b1("Count"), pull("B1:B3", "left")],
        vec![pull("B1:B3", "left"), name_b1("Units")],
        // Another column or table takes the name of one that is gone.
        vec![delete("B:B"), name_b1("Units")],
        vec![
            delete("1:3"),
            r#"{"action":"writeCells","target":"Data!A4:B5","values":[["Units","Item"],[7,8]]}"#
                .to_owned(),
            r#"{"action":"createTable","target":"Data!A4:B5","hasHeaderRow":true,"name":"Sales"}"#
                .to_owned(),
        ],
    ] {
        let mut workbook = with_readers_of_sales();
        check_undo_and_redo(&mut workbook, &edits);

        let mut workbook = with_readers_of_sales();
        check_undo_and_redo_one_by_one(&mut workbook, &edits);
    }
}

/// A name would read the wrong cells without a sign, where a cell shows `#REF!`.
#[test]
fn a_name_and_a_rule_say_what_a_cell_says_about_a_lost_column() {
    for (edit, rule) in [
        (delete("B:B"), "=SUM(#REF!)>#REF!"),
        (pull("B1:B3", "left"), "=SUM(#REF!)>B9"),
        (delete("1:3"), "=SUM(#REF!)>B6"),
        (pull("A1:C3", "up"), "=SUM(#REF!)>B6"),
        (
            r#"{"action":"resizeTable","name":"Sales","target":"Data!A1:A3"}"#.to_owned(),
            "=SUM(#REF!)>B9",
        ),
    ] {
        let mut workbook = with_readers_of_sales();

        make(&mut workbook, &edit);

        let store = workbook.store();
        let names = store.sheet_objects(0, "name").unwrap();
        assert!(
            names.contains(r#""formula":"=SUM(#REF!)""#),
            "{edit}: {names}"
        );
        let rules = store.sheet_objects(0, "conditionalFormat").unwrap();
        assert!(rules.contains(rule), "{edit}: {rules}");
    }
}

/// The column that arrives is another one, whatever its name is.
#[test]
fn a_name_does_not_read_a_new_column_with_the_name_of_a_lost_one() {
    let mut workbook = with_readers_of_sales();
    write(&mut workbook, "Data!D1:D3", r#"[["Units"],[500],[500]]"#);

    make(
        &mut workbook,
        r#"{"action":"resizeTable","name":"Sales","target":"Data!C1:D3"}"#,
    );

    assert_eq!(formula_text(workbook.store(), 0, 1, 4), "=SUM(#REF!)");
    let names = workbook.store().sheet_objects(0, "name").unwrap();
    assert!(!names.contains("Sales[Units]"), "{names}");
}

/// Later steps name the column that a redo inserts by its id, so it has to be the same one.
#[test]
fn a_redo_reads_the_same_columns_or_is_refused_beside_others() {
    let insert = r#"{"action":"insertCells","target":"Data!B:B"}"#;
    let read_it = r#"{"action":"writeCells","target":"Data!F9","values":[[{"formula":"=COUNTA(Sales[Column1])"}]]}"#;
    let show_totals = r#"{"action":"setTableRows","name":"Sales","totals":true}"#;
    for edits in [
        vec![delete("B:B")],
        vec![delete("1:3")],
        vec![insert.to_owned()],
        vec![insert.to_owned(), read_it.to_owned()],
        vec![
            insert.to_owned(),
            read_it.to_owned(),
            show_totals.to_owned(),
        ],
    ] {
        let mut workbook = with_readers_of_sales();
        for edit in &edits {
            make(&mut workbook, edit);
        }
        let edited = but_for_ids(seen(&workbook));
        let undo_all = |workbook: &mut Workbook| {
            for _ in &edits {
                workbook.undo(&UndoOptions::default());
            }
        };
        undo_all(&mut workbook);
        for edit in &edits {
            let redone = workbook.redo(&UndoOptions::default());
            assert_eq!(redone.status, EditStatus::Changed, "{edit}: {redone:?}");
        }
        assert_eq!(but_for_ids(seen(&workbook)), edited, "{edits:?}");

        undo_all(&mut workbook);
        let note =
            r#"[{"type":"note","sheetId":"s1","put":{"id":"o9","cell":"F15","text":"Theirs"}}]"#;
        let theirs: ObjectChanges = from_json(note).unwrap();
        let change = Change::Document(DocumentChanges::from(theirs));
        workbook.make_confirmed(vec![change]).unwrap();
        let with_theirs = seen(&workbook);

        let redone = workbook.redo(&UndoOptions::default());

        assert_eq!(redone.status, EditStatus::Refused, "{edits:?}: {redone:?}");
        assert_eq!(codes(&redone)[0], ProblemCode::ChangedByOther, "{edits:?}");
        assert_eq!(seen(&workbook), with_theirs, "{edits:?}");
    }
}

/// Formulas name it by its id, so the redo must not write the table with another one.
#[test]
fn a_redo_keeps_the_column_that_somebody_has_inserted_into_the_table() {
    let insert = r#"{"action":"insertCells","target":"Data!B:B"}"#.to_owned();
    let rename = change_of_table(r#"{"name":"Orders"}"#);
    // A redo that moves cells is refused beside any change of others.
    for (edit, status) in [
        (insert, EditStatus::Refused),
        (delete("B:B"), EditStatus::Refused),
        (rename, EditStatus::Changed),
    ] {
        for (their_column, place) in [(1, 1_usize), (2, 2)] {
            let mut workbook = with_readers_of_sales();
            make(&mut workbook, &edit);
            workbook.undo(&UndoOptions::default());
            let line = Lines::new(Axis::Column, their_column, 1).unwrap();
            let theirs = Change::Move(MoveChange::Shift {
                sheet: SheetId::new("s1").unwrap(),
                shift: Shift::Lines(LineShift::Insert(line)),
            });
            workbook.make_confirmed(vec![theirs]).unwrap();
            let added = column_ids(&workbook)[place].clone();

            let redone = workbook.redo(&UndoOptions::default());

            let message = format!("{edit} beside a column at {their_column}: {redone:?}");
            assert_eq!(redone.status, status, "{message}");
            let ids = column_ids(&workbook);
            assert!(ids.contains(&added), "{message}\n{ids:?} without {added:?}");
            assert_eq!(ids.len(), 4, "{message}");
        }
    }
}

fn change_of_table(fields: &str) -> String {
    format!(
        r#"{{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{fields}}}"#
    )
}

fn column_ids(workbook: &Workbook) -> Vec<String> {
    let (_, _, tables) = seen(workbook);
    let columns = tables.iter().flat_map(|(_, columns)| columns.as_slice());
    columns.map(|column| format!("{:?}", column.id)).collect()
}

/// Cells and texts as they are, and each table with its area and the names of its columns. An
/// inserted column has another number each time.
fn but_for_ids((cells, texts, tables): Seen) -> impl PartialEq + std::fmt::Debug {
    let without_ids = tables.into_iter().map(|(area, columns)| {
        let all = columns.as_slice().iter();
        let names: Vec<_> = all.map(|column| column.name.clone()).collect();
        (area, names)
    });
    (cells, texts, without_ids.collect::<Vec<_>>())
}

fn with_readers_of_sales() -> Workbook {
    let mut workbook = empty();
    let values = r#"[["Item","Units","Price"],[1,2,3],[10,20,30]]"#;
    write(&mut workbook, "Data!A1:C3", values);
    let table = r#"{"type":"table","sheetId":"s1","put":{"id":"t1","name":"Sales","area":"A1:C3","columns":[{"id":"c1","name":"Item"},{"id":"c2","name":"Units"},{"id":"c3","name":"Price"}]}}"#;
    let name = r#"{"type":"name","sheetId":"s1","put":{"id":"n1","name":"Total","target":{"formula":"=SUM(Sales[Item])"}}}"#;
    let units = r#"{"type":"name","sheetId":"s1","put":{"id":"n2","name":"Pieces","target":{"formula":"=SUM(Sales[Units])"}}}"#;
    let rule = r#"{"type":"conditionalFormat","sheetId":"s1","put":{"id":"f1","priority":1,"areas":["C9:C12"],"condition":{"formula":"=SUM(Sales[Units])>B9"},"style":{"font":{"bold":true}}}}"#;
    add_objects(&mut workbook, &[table, name, units, rule]);
    let formulas = r#"[[{"formula":"=SUM(Sales[Item])"}],[{"formula":"=SUM(Sales[Units])"}],[{"formula":"=SUM(Sales[Price])"}],[{"formula":"=SUM(B2:B3)"}],[{"formula":"=IFERROR(SUM(Sales[#Totals]),7)"}],[{"formula":"=Total"}]]"#;
    write(&mut workbook, "Data!E1:E6", formulas);
    write(
        &mut workbook,
        "Data!B5",
        r#"{"formula":"=SUM(Sales[Units])"}"#,
    );
    write(&mut workbook, "Data!F1", r#"{"formula":"=Pieces"}"#);
    workbook
}
