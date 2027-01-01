//! The plan of edits on a real store.

use sheetwrite_base::{Area, CellPos, Col, Row};
use sheetwrite_document::{
    apply_edits, check_edits, edits_from_json, from_json, CellInput, Change, DocumentChanges, Edit,
    EditOptions, EditResult, EditStatus, EditedWorkbook, Formula, NewIds, Permissions, ProblemCode,
    RuleAnswer, RuleValue, SettingsChange, SheetArea, SheetId, TriedCell, UndoList,
};

use super::changes_in_steps::WholeEdit;
use super::open_workbook::{MadeEdit, OpenWorkbook};
use crate::shown_numbers::NumberFormatter;
use crate::store::edits::confirmed_changes::changes_of;
use crate::store::pivot_tests::{fixture, PivotPayload, SUM};
use crate::store::CellStore;
use crate::types::KIND_EMPTY;
use crate::{translate_formula, KIND_BOOL, KIND_FORMULA};

mod any_edit;
mod copies;
mod fills;
mod header_names;
mod locks;
mod moves;
mod new_tables;
mod object_edits;
mod past_the_end;
mod pasted_texts;
mod query_results;
mod signed_texts;
mod table_pairs;
mod table_rows;
mod tables;
mod tables_to_cells;
mod writes_under_merges;

const ROW_COUNT: u32 = 12;
const COLUMN_COUNT: u32 = 8;

fn size() -> (usize, usize) {
    (
        usize::try_from(COLUMN_COUNT).unwrap(),
        usize::try_from(ROW_COUNT).unwrap(),
    )
}

pub(super) fn store() -> CellStore {
    let (columns, rows) = size();
    let mut store = CellStore::new();
    let data = store.add_sheet(columns, rows);
    store.set_sheet_name(data, "s1", "Data");
    store
}

/// With every cell loaded, blank where `fill` writes nothing.
fn paged_store(unsaved_max: usize, fill: impl Fn(&mut CellStore)) -> CellStore {
    let (columns, rows) = size();
    let mut store = CellStore::new();
    let sheet = store
        .new_paged_sheet(columns, rows, 0, 1 << 20, unsaved_max)
        .unwrap();
    store.set_sheet_name(sheet, "s1", "Data");
    store.begin_page_load();
    for row in 0..rows {
        for column in 0..columns {
            store.clear_cell(sheet, row, column, 0);
        }
    }
    fill(&mut store);
    store.commit_sources();
    store
}

/// Puts objects on the first sheet, each as its type and its JSON.
pub(super) fn put(store: &mut CellStore, objects: &[(&str, &str)]) {
    let changes: Vec<_> = objects
        .iter()
        .map(|(kind, json)| format!(r#"{{"type":"{kind}","sheetId":"s1","put":{json}}}"#))
        .collect();
    let answer = store.change_objects(&format!("[{}]", changes.join(",")));
    assert!(!answer.contains("\"code\""), "{answer}");
}

/// Opens the store without permissions.
fn open<T>(
    store: &mut CellStore,
    new_ids: &NewIds,
    then: impl FnOnce(OpenWorkbook<'_>) -> T,
) -> (T, Option<MadeEdit>) {
    let permissions = Permissions::new(Vec::new()).unwrap();
    let numbers = NumberFormatter::default();
    let read_typing = |locale: &str| numbers.text_reader(locale).boxed();
    let mut made = None;
    let answer = then(OpenWorkbook::new(
        store.changes_in_steps(WholeEdit::New(new_ids)),
        &permissions,
        new_ids,
        &read_typing,
        &mut made,
    ));
    (answer, made)
}

fn check(store: &mut CellStore, edits: &str) -> EditResult {
    let list = edits_from_json(edits).unwrap();
    let (result, made) = open(store, &NewIds::new(1), |workbook| {
        check_edits(list, workbook, &EditOptions::default())
    });
    assert!(made.is_none());
    without_fault(result)
}

pub(crate) fn apply(store: &mut CellStore, edits: &str) -> (EditResult, Option<MadeEdit>) {
    apply_with_ids(store, edits, &NewIds::new(1))
}

pub(super) fn apply_with_ids(
    store: &mut CellStore,
    edits: &str,
    new_ids: &NewIds,
) -> (EditResult, Option<MadeEdit>) {
    make_list(store, edits_from_json(edits).unwrap(), new_ids)
}

fn apply_list(store: &mut CellStore, list: Vec<Edit>) -> (EditResult, Option<MadeEdit>) {
    make_list(store, list, &NewIds::new(1))
}

fn make_list(
    store: &mut CellStore,
    list: Vec<Edit>,
    new_ids: &NewIds,
) -> (EditResult, Option<MadeEdit>) {
    open(store, new_ids, |workbook| {
        without_fault(apply_edits(list, workbook, &EditOptions::default()))
    })
}

/// No test expects a mistake of our own, so each of them finds one.
fn without_fault(result: EditResult) -> EditResult {
    let mut problems = result.problems.iter();
    let fault = problems.find(|problem| problem.code == ProblemCode::InternalFault);
    assert!(fault.is_none(), "{fault:?}");
    result
}

/// Objects without what tables remember of removed columns, which an undo leaves as it is.
fn without_numbers(objects: &str) -> String {
    let mut parts = objects.split(r#","lastRemovedNumber":"#);
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |start, rest| {
        start + rest.trim_start_matches(|digit: char| digit.is_ascii_digit())
    })
}

fn write(target: &str, values: &str) -> String {
    format!(r#"[{{"action":"writeCells","target":"{target}","values":{values}}}]"#)
}

fn clear(target: &str) -> String {
    format!(r#"[{{"action":"clearCells","target":"{target}"}}]"#)
}

pub(super) fn codes(result: &EditResult) -> Vec<(ProblemCode, String)> {
    let problems = result.problems.iter();
    problems
        .map(|problem| {
            let place = problem.location.as_ref().map(ToString::to_string);
            (problem.code, place.unwrap_or_default())
        })
        .collect()
}

#[test]
fn a_lock_and_a_rule_decide_with_the_cells_of_the_store() {
    let mut store = store();
    put(
        &mut store,
        &[
            (
                "protectedRange",
                r#"{"id":"r1","areas":["A1:B6"],"label":"Orders","lockedWhen":"=$H1=\"Done\""}"#,
            ),
            (
                "validationRule",
                r#"{"id":"v1","areas":["C1:C6"],"alert":{"style":"stop"},"condition":{"decimal":{"compare":{"less":"=$G1"}}}}"#,
            ),
            (
                "validationRule",
                r#"{"id":"v2","areas":["D1:D6"],"alert":{"style":"stop"},"condition":{"list":{"items":{"source":"=$F$1:$F$3"}}}}"#,
            ),
        ],
    );
    // Calculated, and nobody has asked for the result yet.
    store.set_formula(0, 1, 7, "=\"Do\"&\"ne\"", 0);
    store.set_number(0, 0, 6, 10.0, 0);
    store.set_string(0, 1, 5, "North", 0);

    for (edit, expected) in [
        (
            write("Data!A1:B3", "1"),
            vec![(ProblemCode::Locked, "Data!A2:B2")],
        ),
        (
            clear("Data!A:B"),
            vec![
                (ProblemCode::NoChange, "Data!A:B"),
                (ProblemCode::Locked, "Data!A2:B2"),
            ],
        ),
        (write("Data!C1", "9"), vec![]),
        (
            write("Data!C1:C2", "[[10],[-1]]"),
            vec![(ProblemCode::Validation, "Data!C1")],
        ),
        (
            write(
                "Data!D1:D3",
                "[[\"north\"],[\"South\"],[{\"formula\":\"=A1\"}]]",
            ),
            vec![(ProblemCode::Validation, "Data!D2")],
        ),
        (
            write("Data!E1", r#"{"formula":"=SUM("}"#),
            vec![(ProblemCode::FormulaSyntax, "Data!E1")],
        ),
        (write("Data!H13:I14", "1"), vec![]),
        // Together with the first cells, the sheet can't store this one.
        (
            write("Data!XFD1048576", "1"),
            vec![(ProblemCode::NoRoom, "")],
        ),
        (
            write("Gone!A1", "1"),
            vec![(ProblemCode::SheetNotFound, "Gone!A1")],
        ),
    ] {
        let result = check(&mut store, &edit);
        let mut found = codes(&result);
        found.retain(|(code, _)| *code != ProblemCode::NoChange);
        let mut wanted: Vec<_> = expected
            .into_iter()
            .filter(|(code, _)| *code != ProblemCode::NoChange)
            .map(|(code, at)| (code, at.to_owned()))
            .collect();
        wanted.sort_by(|one, other| one.1.cmp(&other.1));
        assert_eq!(found, wanted, "{edit}");
    }
}

/// The status in H1 is calculated from G1, so the second edit is right only with a
/// result from between the two.
#[test]
fn an_edit_is_judged_after_the_ones_before_it() {
    let mut store = store();
    let lock = r#"{"id":"r1","areas":["A1:B6"],"lockedWhen":"=$H1=\"Done\""}"#;
    put(&mut store, &[("protectedRange", lock)]);
    store.set_formula(0, 0, 7, "=G1&\"\"", 0);
    store.commit_sources();

    let status = write("Data!G1", "\"Done\"");
    let row = write("Data!A1:A2", "7");
    let list = |first: &str, second: &str| {
        let inner = [first, second].map(|one| one.trim_matches(['[', ']']));
        format!("[{}]", inner.join(","))
    };
    let is_untouched = |store: &CellStore| {
        let cells = [(0, 0), (1, 0), (0, 6)];
        cells
            .iter()
            .all(|&(row, column)| store.get_cell(0, row, column).kind() == KIND_EMPTY)
    };

    let locks_first = list(&status, &row);
    assert_eq!(check(&mut store, &locks_first).status, EditStatus::Refused);
    let (refused, nothing_made) = apply(&mut store, &locks_first);
    assert_eq!(
        codes(&refused),
        [(ProblemCode::Locked, "Data!A1".to_owned())]
    );
    assert_eq!(refused.status, EditStatus::Refused);
    assert!(nothing_made.is_none() && is_untouched(&store));

    let (applied, finished) = apply(&mut store, &list(&row, &status));
    assert_eq!(applied.status, EditStatus::Changed);
    assert_eq!(applied.local_revision, refused.local_revision + 1);
    assert_eq!(store.get_cell(0, 0, 0).num(), 7.0);
    let made = finished.unwrap();
    assert_eq!(made.undo_list, UndoList::Added);

    // One undo takes back both edits. It is a change that the next edit hears of.
    store
        .make_confirmed(&changes_of(&made.changes.undo))
        .unwrap();
    assert!(is_untouched(&store));
    let changed = apply(&mut store, &row).0;
    assert_eq!(changed.status, EditStatus::Changed);
    assert_eq!(changed.local_revision, applied.local_revision + 2);
}

/// B has dollars, C is a text column, D2 has a link, E is General in small letters, and G
/// reads German numbers.
#[test]
fn a_typed_text_and_a_format_start_from_what_the_cell_shows() {
    let mut store = store();
    let columns = r##"[
        {"firstIndex":1,"lastIndex":1,"settings":{"format":{"numberFormat":{"code":"$0.00"}}}},
        {"firstIndex":2,"lastIndex":2,"settings":{"format":{"numberFormat":{"code":"@"}}}},
        {"firstIndex":4,"lastIndex":4,"settings":{"format":{"numberFormat":{"code":"general"}}}},
        {"firstIndex":6,"lastIndex":6,"settings":{"numberLocale":"de-DE"}}
    ]"##;
    let settings = SettingsChange::Columns(from_json(columns).unwrap());
    let of_sheet = DocumentChanges {
        settings: vec![(SheetId::new("s1").unwrap(), settings)],
        ..DocumentChanges::default()
    };
    store.make_confirmed(&[Change::Document(of_sheet)]).unwrap();
    let link = r#"{"id":"l1","areas":["D2"],"target":{"web":"https://example.com"}}"#;
    put(&mut store, &[("link", link)]);

    let style_of = |store: &CellStore, column| {
        let number = store.get_cell(0, 1, column).style();
        store.styles_as_json(&[number])
    };
    apply(
        &mut store,
        r#"[{"action":"enterText","target":"Data!A2:E2","text":"5%"}]"#,
    );
    assert_eq!(store.get_cell(0, 1, 0).num(), 0.05);
    assert_eq!(style_of(&store, 0), r#"[{"numberFormat":{"code":"0%"}}]"#);
    assert_eq!(store.get_cell(0, 1, 1).num(), 0.05);
    assert_eq!(store.get_cell(0, 1, 1).style(), 0, "B keeps its dollars");
    assert_eq!(store.get_cell(0, 1, 2).string().as_deref(), Some("5%"));
    assert!(style_of(&store, 3).contains("#0563c1"), "D is still a link");
    assert_eq!(style_of(&store, 4), r#"[{"numberFormat":{"code":"0%"}}]"#);

    apply(
        &mut store,
        r#"[{"action":"enterText","target":"Data!F1:G1","text":"1,5"}]"#,
    );
    assert_eq!(store.get_cell(0, 0, 6).num(), 1.5);
    assert!(
        store.get_cell(0, 0, 5).num() != 1.5,
        "F reads English numbers"
    );

    let bold = r#"[{"action":"setCellStyle","target":"Data!B2","style":{"font":{"bold":true}}}]"#;
    apply(&mut store, bold);
    let shown = style_of(&store, 1);
    assert!(shown.contains("$0.00") && shown.contains("bold"), "{shown}");
    assert_eq!(apply(&mut store, bold).0.status, EditStatus::Unchanged);

    // F2 is blank, so only its format goes.
    apply(&mut store, &bold.replace("B2", "F2"));
    let both = r#"[{"action":"clearCells","target":"Data!F2","parts":["content","styles"]}]"#;
    let cleared = apply(&mut store, both).0;
    assert_eq!(cleared.status, EditStatus::Changed);
    assert!(codes(&cleared).is_empty());
}

/// B is German, whose signs the engine knows, and C is Italian.
#[test]
fn a_text_typed_in_an_unknown_language_is_refused_with_a_way_out() {
    let mut store = store();
    let columns = r#"[
        {"firstIndex":1,"lastIndex":1,"settings":{"numberLocale":"de-DE"}},
        {"firstIndex":2,"lastIndex":2,"settings":{"numberLocale":"it-IT"}}
    ]"#;
    let settings = SettingsChange::Columns(from_json(columns).unwrap());
    let of_sheet = DocumentChanges {
        settings: vec![(SheetId::new("s1").unwrap(), settings)],
        ..DocumentChanges::default()
    };
    store.make_confirmed(&[Change::Document(of_sheet)]).unwrap();

    let typed =
        |target: &str| format!(r#"[{{"action":"enterText","target":"{target}","text":"1,5"}}]"#);
    apply(&mut store, &typed("Data!B2"));
    assert_eq!(store.get_cell(0, 1, 1).num(), 1.5);

    let (refused, made) = apply(&mut store, &typed("Data!C2"));
    assert!(made.is_none());
    let [problem] = refused.problems.as_slice() else {
        panic!("{:?}", refused.problems);
    };
    assert!(problem.message.contains("\"it-IT\""), "{}", problem.message);
    assert!(problem.hint.contains("number locale"), "{}", problem.hint);
}

/// Row 3 is locked and becomes row 4.
#[test]
fn a_lock_goes_with_its_row_when_a_row_is_inserted_above() {
    let mut store = store();
    let lock = r#"{"id":"r1","areas":["A1:B6"],"lockedWhen":"=$H1=\"Done\""}"#;
    put(&mut store, &[("protectedRange", lock)]);
    store.set_string(0, 2, 7, "Done", 0);

    let mut write_after_insert = |cell: &str| {
        let insert = r#"{"action":"insertCells","target":"Data!1:1"}"#;
        let edit = format!(r#"{{"action":"writeCells","target":"{cell}","values":7}}"#);
        let result = check(&mut store, &format!("[{insert},{edit}]"));
        (result.status, codes(&result))
    };

    assert_eq!(
        write_after_insert("Data!A3"),
        (EditStatus::Changed, Vec::new()),
        "locked before the insert"
    );
    assert_eq!(
        write_after_insert("Data!A4"),
        (
            EditStatus::Refused,
            vec![(ProblemCode::Locked, "Data!A4".to_owned())]
        ),
        "open before the insert"
    );
}

/// Row 1 is locked and row 2 isn't, as long as the other sheet is there.
#[test]
fn a_lock_follows_the_sheet_that_it_reads() {
    let mut store = store();
    let status = store.add_sheet(1, 2);
    store.set_sheet_name(status, "s2", "Status");
    store.set_string(status, 0, 0, "Done", 0);
    let lock =
        r#"{"id":"r1","areas":["A1:B2"],"lockedWhen":"=Status!$A1=\"Done\"","permission":"p"}"#;
    put(&mut store, &[("protectedRange", lock)]);

    let locked_rows = |store: &mut CellStore| {
        ["Data!A1", "Data!A2"].map(|cell| !codes(&check(store, &write(cell, "7"))).is_empty())
    };
    let ranges = |store: &CellStore| store.sheet_objects(0, "protectedRange").unwrap();
    assert_eq!(locked_rows(&mut store), [true, false]);

    assert!(store.rename_sheet(status, "s2", "New status"));
    assert!(ranges(&store).contains("='New status'!$A1="));
    assert_eq!(locked_rows(&mut store), [true, false], "renamed");

    assert!(store.remove_sheet(status));
    assert!(ranges(&store).contains("=#REF!"), "{}", ranges(&store));
    assert_eq!(locked_rows(&mut store), [true, true], "removed");
    let undo = store.take_side_effects().unwrap();
    assert!(undo.contains("'New status'!$A1="), "{undo}");
}

#[test]
fn a_write_of_what_the_cells_hold_changes_nothing() {
    let mut store = store();
    store.set_number(0, 0, 0, 2.0, 0);
    store.set_string(0, 0, 1, "a", 0);
    store.set_bool(0, 0, 2, true, 0);
    store.set_formula(0, 0, 3, "=A1*2", 0);
    store.set_formula(0, 4, 0, "=SEQUENCE(3)", 0);

    let same = r#"[[2,"a",true,{"formula":"=A1*2"},null]]"#;
    for (edit, status) in [
        (write("Data!A1", same), EditStatus::Unchanged),
        (write("Data!A1", "[[2,\"A\"]]"), EditStatus::Changed),
        (write("Data!A1", "\"2\""), EditStatus::Changed),
        (write("Data!D1", "4"), EditStatus::Changed),
        (write("Data!A6:A7", "null"), EditStatus::Unchanged),
        (clear("Data!E:H"), EditStatus::Unchanged),
        (clear("Data!A1:H1"), EditStatus::Changed),
    ] {
        assert_eq!(check(&mut store, &edit).status, status, "{edit}");
    }
}

#[test]
fn a_part_of_a_spill_cannot_be_cleared() {
    let mut store = store();
    store.set_formula(0, 4, 0, "=SEQUENCE(3)", 0);

    let part = check(&mut store, &clear("Data!A6"));
    assert_eq!(
        codes(&part),
        [(ProblemCode::SplitsSpill, "Data!A5:A7".to_owned())]
    );
    for edit in [
        clear("Data!A5:A6"),
        clear("Data!A1:A5,A7"),
        write("Data!A6", "1"),
    ] {
        let result = check(&mut store, &edit);
        assert_eq!(result.status, EditStatus::Changed, "{edit}");
    }
}

#[test]
fn a_sheet_with_a_data_source_says_what_is_missing_and_what_fits() {
    let (columns, rows) = size();
    let mut unloaded = CellStore::new();
    let sheet = unloaded
        .new_paged_sheet(columns, rows, 0, 1 << 20, 0)
        .unwrap();
    unloaded.set_sheet_name(sheet, "s1", "Data");
    let result = check(&mut unloaded, &clear("Data!B2:C3"));
    assert_eq!(
        codes(&result),
        [(ProblemCode::NotLoaded, "Data!B2".to_owned())]
    );

    let mut small = paged_store(4, |_| ());
    small.set_number(0, 0, 0, 1.0, 0);
    for (edits, status) in [
        (write("Data!B1:B3", "1"), EditStatus::Changed),
        (write("Data!B1:B4", "1"), EditStatus::Refused),
        // A1 is unsaved already.
        (write("Data!A1:A4", "7"), EditStatus::Changed),
        // The same cells twice need room once.
        (
            format!(
                "[{},{}]",
                write("Data!B1:B3", "1").trim_matches(['[', ']']),
                write("Data!B1:B3", "2").trim_matches(['[', ']'])
            ),
            EditStatus::Changed,
        ),
    ] {
        let result = check(&mut small, &edits);
        assert_eq!(result.status, status, "{edits}: {:?}", codes(&result));
    }
}

/// What the formula shows in a workbook where the value was really written.
fn shown_after_write(mut store: CellStore, formula: &str, value: &CellInput<'_>) -> RuleValue {
    match value {
        CellInput::Number(number) => store.set_number(0, 3, 1, *number, 0),
        CellInput::Bool(is_true) => store.set_bool(0, 3, 1, *is_true, 0),
        CellInput::Text(text) => store.set_string(0, 3, 1, text, 0),
        CellInput::Blank | CellInput::Formula(_) | CellInput::Error(_) => {
            store.clear_cell(0, 3, 1, 0);
        }
    }
    store.set_formula(0, 11, 7, formula, 0);
    store.commit_sources();

    let cell = store.get_cell(0, 11, 7);
    match cell.kind() {
        KIND_FORMULA => RuleValue::Number(cell.num()),
        KIND_BOOL if cell.num() == 0.0 => RuleValue::False,
        KIND_BOOL => RuleValue::True,
        _ => RuleValue::Other,
    }
}

/// Rules written for B2 and asked in B4, and whether a sheet with a data source
/// can tell. `Own` is that cell, `Whole` a range over it, and `Beside` lies in
/// another column.
const RULES_FOR_B2: [(&str, bool); 24] = [
    ("=B2>A2", true),
    ("=LEN(B2)", true),
    ("=B2", true),
    ("=Data!B2+1", true),
    ("=ISTEXT($B2)", true),
    ("=ISBLANK(B2)", true),
    ("=A2", true),
    ("=SUM($A$1:$A$8)", true),
    ("=COUNTIF($A$1:$A$8,B2)=1", true),
    ("=MATCH(B2,$A$1:$A$8,0)", true),
    ("=B2>Beside", true),
    ("=SUM(Beside)", true),
    ("=COUNTIF($B$1:$B$8,B2)=1", false),
    ("=COUNTIF(B2,\">5\")=1", false),
    ("=COUNTBLANK(B2)=0", false),
    ("=ROW(B2)=4", false),
    ("=SUBTOTAL(9,B2)>5", false),
    ("=ISREF(B2)", false),
    ("=SUM(B2,A2)", false),
    ("=XOR(B2,FALSE)", false),
    ("=Own>5", false),
    ("=INDIRECT(\"B4\")>5", false),
    ("=COUNTIF(Whole,B2)=1", false),
    ("=OFFSET(A2,0,1)>5", false),
];

#[test]
fn a_rule_sees_the_new_value_as_if_it_were_written() {
    let fill = |store: &mut CellStore| {
        for row in 0..8_u32 {
            let at = usize::try_from(row).unwrap();
            store.set_number(0, at, 0, f64::from(row), 0);
            store.set_number(0, at, 1, f64::from(row % 3), 0);
        }
        for (name, row, column, last_row) in
            [("Own", 3, 1, 3), ("Whole", 0, 1, 7), ("Beside", 2, 0, 2)]
        {
            assert!(store.set_named_range(name, -1, 0, row, column, last_row, column));
        }
    };
    let dense = || {
        let mut store = store();
        fill(&mut store);
        store
    };
    let paged = || paged_store(0, fill);
    let at = |row, column| CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    };
    let values = [
        CellInput::Number(1.0),
        CellInput::Number(9.0),
        CellInput::Bool(true),
        CellInput::Text("ab".into()),
        CellInput::Blank,
    ];

    for (formula, is_told_when_paged) in RULES_FOR_B2 {
        let rule = Formula::new(formula).unwrap();
        let in_cell = translate_formula(formula, 2, 0);

        for value in &values {
            let tried = [TriedCell {
                at: at(3, 1),
                value: value.clone(),
            }];
            let expected = shown_after_write(dense(), &in_cell, value);
            let when_paged = if is_told_when_paged {
                expected
            } else {
                RuleValue::NotLoaded
            };

            let context = format!("{formula} with {value:?}");
            assert_eq!(value_in_view(dense(), &rule, &tried), expected, "{context}");
            assert_eq!(
                value_in_view(paged(), &rule, &tried),
                when_paged,
                "{context}"
            );
        }
    }
}

/// For a rule that is written for B2. Nothing of the tried value may stay behind.
fn value_in_view(mut store: CellStore, rule: &Formula, tried: &[TriedCell<'_>]) -> RuleValue {
    let sheet_id = SheetId::new("s1").unwrap();
    let first_cell = CellPos {
        row: Row::new(1).unwrap(),
        col: Col::new(1).unwrap(),
    };

    let (found, _) = open(&mut store, &NewIds::new(1), |workbook| {
        workbook.rule_values(&sheet_id, rule, first_cell, tried)
    });
    let held = store.get_cell(0, 3, 1);
    assert_eq!((held.num().to_bits(), held.string()), (0, None));
    found[0]
}

#[test]
fn a_list_follows_the_cell_and_compares_texts() {
    let mut store = store();
    store.set_number(0, 0, 5, 2.0, 0);
    store.set_string(0, 1, 5, "Yes", 0);
    store.set_formula(0, 2, 5, "=1=1", 0);
    assert!(store.set_named_range("Choices", -1, 0, 0, 5, 2, 5));
    store.set_string(0, 0, 6, "Choices", 0);

    let mut answers = |source: &str, values: &[CellInput<'static>]| {
        let tried: Vec<_> = (0..)
            .zip(values)
            .map(|(row, value)| TriedCell {
                at: CellPos {
                    row: Row::new(row).unwrap(),
                    col: Col::new(0).unwrap(),
                },
                value: value.clone(),
            })
            .collect();
        let sheet_id = SheetId::new("s1").unwrap();
        let list = Formula::new(source).unwrap();
        let (found, _) = open(&mut store, &NewIds::new(1), |workbook| {
            workbook.list_answers(&sheet_id, &list, CellPos::A1, &tried)
        });
        found
    };

    use RuleAnswer::{Fails, Passes};
    let values = [
        CellInput::Text("2".into()),
        CellInput::Text("YES".into()),
        CellInput::Bool(true),
        CellInput::Number(3.0),
        CellInput::Bool(false),
    ];
    for source in [
        "=$F$1:$F$3",
        "=Choices",
        "=Data!$F:$F",
        "=INDIRECT($G$1)",
        "=OFFSET($F$1,0,0,3,1)",
        "=IF($G$1=\"Choices\",$F$1:$F$3,$A$1:$A$3)",
        "=$F$1:INDEX($F:$F,3)",
    ] {
        assert_eq!(
            answers(source, &values),
            [Passes, Passes, Passes, Fails, Fails],
            "{source}"
        );
    }
    // Each row has its own list of one cell.
    assert_eq!(
        answers("=$F1", &values),
        [Passes, Passes, Passes, Fails, Fails]
    );
    assert_eq!(
        answers("=$F2", &values),
        [Fails, Fails, Fails, Fails, Fails]
    );
    assert_eq!(
        answers("=INDIRECT(\"F\"&ROW())", &values),
        [Passes, Passes, Passes, Fails, Fails]
    );
    assert_eq!(answers("=Gone", &values), [Fails; 5]);
    assert_eq!(answers("=INDIRECT(\"Gone\")", &values), [Fails; 5]);
}

#[test]
fn a_list_with_a_relative_column_differs_by_column() {
    let mut store = store();
    store.set_string(0, 1, 5, "Yes", 0);
    store.set_string(0, 0, 6, "Choices", 0);
    let sheet_id = SheetId::new("s1").unwrap();
    let source = Formula::new("=F$1:F$3").unwrap();

    let tried = [
        (0, 0, "yes"),
        (1, 0, "choices"),
        (0, 1, "yes"),
        (1, 1, "choices"),
    ]
    .map(|(row, column, text)| TriedCell {
        at: CellPos {
            row: Row::new(row).unwrap(),
            col: Col::new(column).unwrap(),
        },
        value: CellInput::Text(text.into()),
    });
    let (found, _) = open(&mut store, &NewIds::new(1), |workbook| {
        workbook.list_answers(&sheet_id, &source, CellPos::A1, &tried)
    });

    assert_eq!(
        found,
        [
            RuleAnswer::Passes,
            RuleAnswer::Fails,
            RuleAnswer::Fails,
            RuleAnswer::Passes
        ]
    );
}

#[test]
fn nothing_is_written_into_a_pivot() {
    let (mut store, source, output) = fixture(12);
    store.set_sheet_name(source, "s1", "Data");
    store.set_sheet_name(output, "s2", "Report");
    let pivot = PivotPayload {
        source,
        last_row: 12,
        last_col: 2,
        rows: &[0],
        columns: &[1],
        value_field: 2,
        aggregations: &[SUM],
        ..PivotPayload::default()
    };
    assert!(store.set_pivots(output, &pivot.numbers(), vec!["pivot".into()]));
    store.recompute(output);

    let status = store.pivot_status(output);
    let [row, column, rows, columns] = [status[1], status[2], status[3], status[4]];
    assert!(rows > 2 && columns > 2);

    let cell = |row_index: u32, column_index: u32| {
        let letter = char::from(b'A' + u8::try_from(column_index).unwrap());
        format!("Report!{letter}{}", row_index + 1)
    };
    let last = cell(row + rows - 1, column + columns - 1);
    for edit in [
        write(&cell(row, column), "1"),
        write(&last, "1"),
        clear(&last),
    ] {
        let result = check(&mut store, &edit);
        assert_eq!(result.status, EditStatus::Refused, "{edit}");
        assert_eq!(codes(&result)[0].0, ProblemCode::PivotOutput, "{edit}");
    }

    let beside = write(&cell(row, column + columns), "1");
    assert_eq!(check(&mut store, &beside).status, EditStatus::Changed);
}

/// What isn't loaded and what is empty are two answers.
#[test]
fn a_cell_that_is_not_loaded_is_not_taken_for_an_empty_one() {
    let (columns, rows) = size();
    let mut unloaded = CellStore::new();
    let sheet = unloaded
        .new_paged_sheet(columns, rows, 0, 1 << 20, 0)
        .unwrap();
    unloaded.set_sheet_name(sheet, "s1", "Data");
    let empty = paged_store(0, |_| ());

    let cells = SheetArea {
        sheet_id: SheetId::new("s1").unwrap(),
        area: Area::new(CellPos::A1, CellPos::A1),
    };
    for (mut store, is_known) in [(unloaded, false), (empty, true)] {
        open(&mut store, &NewIds::new(1), |workbook| {
            assert_eq!(workbook.cells_not_loaded(&cells).is_none(), is_known);
        });
    }
}

/// What lies past the edge of the sheet is blank, and nobody has to wait for it.
#[test]
fn nothing_past_the_edge_of_a_loaded_sheet_is_waited_for() {
    const SORT: &str = r#"[{"action":"sortRows","target":"Data!1:3","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}]"#;
    let fill = |store: &mut CellStore| {
        for (row, number) in [3.0, 1.0, 2.0].into_iter().enumerate() {
            store.set_number(0, row, 0, number, 0);
        }
    };
    let insert = |target: &str| format!(r#"[{{"action":"insertCells","target":"{target}"}}]"#);
    let delete = |target: &str| format!(r#"[{{"action":"deleteCells","target":"{target}"}}]"#);
    let copy = |source: &str, target: &str| {
        format!(r#"[{{"action":"copyCells","source":"{source}","target":"{target}"}}]"#)
    };
    let edits = [
        insert("Data!3:3"),
        insert("Data!B:B"),
        delete("Data!3:3"),
        delete("Data!B:B"),
        r#"[{"action":"insertCells","target":"Data!A3","shift":"down"}]"#.to_owned(),
        r#"[{"action":"insertCells","target":"Data!A3","shift":"right"}]"#.to_owned(),
        r#"[{"action":"deleteCells","target":"Data!A3","shift":"up"}]"#.to_owned(),
        clear("Data!2:3"),
        clear("Data!A:B"),
        clear("Data!A1:Z40"),
        write("Data!Z40", "1"),
        write("Data!2:2", "1"),
        copy("Data!1:1", "Data!5:5"),
        copy("Data!1:1", "Data!30:30"),
        copy("Data!A:A", "Data!C:C"),
        copy("Data!A1:Z3", "Data!A5"),
        r#"[{"action":"moveCells","source":"Data!A1:Z3","startCell":"Data!A5"}]"#.to_owned(),
        r#"[{"action":"setCellStyle","target":"Data!2:3","style":{"font":{"bold":true}}}]"#
            .to_owned(),
        SORT.to_owned(),
        SORT.replace("1:3", "A1:Z40"),
    ];
    let lock = r#"{"id":"r1","areas":["A1:Z40"],"lockedWhen":"=$Z1=\"Done\""}"#;

    let mut waiting = Vec::new();
    for edit in &edits {
        for objects in [&[][..], &[("protectedRange", lock)]] {
            let mut loaded = paged_store(500, fill);
            put(&mut loaded, objects);
            let problems = codes(&check(&mut loaded, edit));
            let missing = problems
                .into_iter()
                .find(|(code, _)| *code == ProblemCode::NotLoaded);
            waiting.extend(missing.map(|(_, place)| (edit, objects.len(), place)));
        }
    }
    assert_eq!(waiting, []);
}

/// It must not count the cells of all earlier edits again for each one.
#[test]
fn many_edits_need_room_together() {
    let mut store = paged_store(4, |_| ());
    let list = |edits: Vec<String>| {
        let inner: Vec<&str> = edits
            .iter()
            .map(|one| one.trim_matches(['[', ']']))
            .collect();
        format!("[{}]", inner.join(","))
    };

    let four = list(
        (1..=4)
            .map(|row| write(&format!("Data!A{row}"), "1"))
            .collect(),
    );
    assert_eq!(check(&mut store, &four).status, EditStatus::Changed);
    let five = list(
        (1..=5)
            .map(|row| write(&format!("Data!A{row}"), "1"))
            .collect(),
    );
    let refused = check(&mut store, &five);
    assert_eq!(codes(&refused), [(ProblemCode::NoRoom, String::new())]);
}
