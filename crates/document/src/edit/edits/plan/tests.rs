mod edits_in_between;
mod locked_rows;
pub(in crate::edit::edits) mod model;
mod validated_values;

use std::collections::BTreeSet;

use super::{PlannedList, Planner};
use crate::address::A1Reference;
use crate::cells::cell_block::BlockCell;
use crate::cells::cell_block::BlockSize;
use crate::edit::change::CellChange;
use crate::edit::change::Change;
use crate::edit::change::ChangeRefusal;
use crate::edit::change::NoRoom;
use crate::edit::edits::apply::EditOptions;
use crate::edit::edits::apply::Permissions;
use crate::edit::edits::edit::edits_from_json;
use crate::edit::edits::result::EditResult;
use crate::edit::edits::result::EditStatus;
use crate::problem::{Problem, ProblemCode, ProblemSeverity};
use crate::record::from_json;
use crate::record::short_text::KeptText;
use model::{area, clear, skipping, write, Model, TOTALS};

fn with_permission(permission: &str) -> EditOptions {
    let given = from_json::<KeptText>(&format!("\"{permission}\"")).unwrap();
    EditOptions {
        permissions: Permissions::new(vec![given]).unwrap(),
        ..EditOptions::default()
    }
}

/// All places of a problem.
fn places_of(problem: &Problem) -> Vec<A1Reference> {
    match &problem.places {
        Some(places) => places.as_slice().to_vec(),
        None => problem.location.iter().cloned().collect(),
    }
}

/// The code, the edit and the first place of a problem.
type Reported = (ProblemCode, Option<u32>, String);

fn problems(result: &EditResult) -> Vec<Reported> {
    let list = result.problems.iter();
    list.map(|problem| {
        let location = problem.location.as_ref().map(ToString::to_string);
        (
            problem.code,
            problem.edit_index,
            location.unwrap_or_default(),
        )
    })
    .collect()
}

fn written(result: &EditResult) -> Vec<String> {
    let cells = result.written_cells.iter();
    cells.map(ToString::to_string).collect()
}

#[test]
fn writes_rows_one_value_and_a_formula_that_follows_its_cells() {
    let mut model = Model::default();
    let result = model.apply_json(
        r#"[
            {"action":"writeCells","target":"data!A1","values":[[2,{"formula":"=A1*2"}],["a",true]]},
            {"action":"writeCells","target":"Other!B1:C2","values":{"formula":"=@"}},
            {"action":"writeCells","target":"Other!A1:A2,A4","values":"=x"}
        ]"#,
        &EditOptions::default(),
    );

    assert_eq!(result.status, EditStatus::Changed);
    assert_eq!(result.local_revision, 8);
    assert_eq!(
        written(&result),
        ["Data!A1:B2", "Other!B1:C2", "Other!A1:A2", "Other!A4"]
    );

    let held = |sheet: &str, row, column| {
        let content = model.cells.get(&(sheet.to_owned(), row, column));
        content.map_or("", String::as_str)
    };
    assert_eq!(held("s1", 0, 0), "Number(2.0)");
    assert_eq!(held("s1", 0, 1), "=A1*2");
    assert_eq!(held("s1", 1, 0), "Text(\"a\")");
    assert_eq!(held("s1", 1, 1), "Bool(true)");
    assert_eq!(held("s2", 0, 1), "=@");
    assert_eq!(held("s2", 1, 2), "=@+1,1");
    assert_eq!(held("s2", 3, 0), "Text(\"=x\")");
}

/// Whatever is asked about protected cells, the good edit before the refused one
/// isn't made either.
fn assert_refused(model: &Model, edit: &str, code: ProblemCode, location: &str) {
    let good = write("Data!D7", "5");

    for options in [EditOptions::default(), skipping()] {
        let mut edited = model.clone();
        let result = edited.apply_json(&format!("[{good},{edit}]"), &options);

        assert_eq!(result.status, EditStatus::Refused, "{edit}");
        assert_eq!(
            problems(&result),
            [(code, Some(1), location.to_owned())],
            "{edit}"
        );
        assert!(written(&result).is_empty(), "{edit}");
        assert_eq!(&edited, model, "{edit}");
    }
}

#[test]
fn refuses_a_wrong_place_size_or_formula() {
    for (target, values, code, location) in [
        ("A1", "1", ProblemCode::InvalidAddress, "A1"),
        ("Gone!A1", "1", ProblemCode::SheetNotFound, "Gone!A1"),
        ("Data!A9", "1", ProblemCode::OutsideSheet, "Data!A9"),
        ("Data!B:G", "1", ProblemCode::OutsideSheet, "Data!B1:G8"),
        ("Data!8:9", "1", ProblemCode::OutsideSheet, "Data!A8:F9"),
        (
            "Data!F8",
            "[[1,2]]",
            ProblemCode::OutsideSheet,
            "Data!F8:G8",
        ),
        (
            "Data!XFD1",
            "[[1,2]]",
            ProblemCode::OutsideSheet,
            "Data!XFD1",
        ),
        (
            "Data!A1:B2",
            "[[1,2]]",
            ProblemCode::InvalidEdit,
            "Data!A1:B2",
        ),
        (
            "Data!A1,B2",
            "[[1]]",
            ProblemCode::InvalidEdit,
            "Data!A1,B2",
        ),
        (
            "Data!B2",
            r#"[[{"formula":"=("}]]"#,
            ProblemCode::FormulaSyntax,
            "Data!B2",
        ),
    ] {
        assert_refused(&Model::default(), &write(target, values), code, location);
    }
}

#[test]
fn refuses_to_change_calculated_cells_and_to_clear_unknown_ones() {
    let with_pivot = Model {
        pivot: Some(area((2, 2), (4, 4))),
        ..Model::default()
    };
    let output = "Data!C3:E5";
    assert_refused(
        &with_pivot,
        &write("Data!C3", "1"),
        ProblemCode::PivotOutput,
        output,
    );
    assert_refused(
        &with_pivot,
        &clear("Data!A1:F8"),
        ProblemCode::PivotOutput,
        output,
    );

    let with_spill = Model {
        spill: Some(area((2, 2), (4, 2))),
        ..Model::default()
    };
    assert_refused(
        &with_spill,
        &clear("Data!C4"),
        ProblemCode::SplitsSpill,
        "Data!C3:C5",
    );

    let loading = Model {
        not_loaded: BTreeSet::from([("s1".to_owned(), 1, 1)]),
        ..Model::default()
    };
    let styles = r#"{"action":"clearCells","target":"Data!A1:C3","parts":["styles"]}"#;
    for list in [clear("Data!A1:C3").as_str(), styles] {
        assert_refused(&loading, list, ProblemCode::NotLoaded, "Data!B2");
    }
}

/// Two edits can fit alone and not together, and memory can end at any time.
#[test]
fn refuses_edits_that_there_is_no_room_for() {
    let small = Model {
        unsaved_cells_max: 3,
        ..Model::default()
    };
    let without_memory = Model {
        has_memory: false,
        ..Model::default()
    };
    let edits = format!(
        "[{},{}]",
        write("Data!A2:B2", "1"),
        write("Data!A3:B3", "1")
    );

    for model in [&small, &without_memory] {
        let mut edited = model.clone();
        let result = edited.apply_json(&edits, &EditOptions::default());

        assert_eq!(result.status, EditStatus::Refused);
        assert!(written(&result).is_empty());
        assert_eq!(
            problems(&result),
            [(ProblemCode::NoRoom, None, String::new())]
        );
        assert_eq!(&edited, model);
    }
}

/// Only what the workbook really can't do may read as "isn't possible here yet".
#[test]
fn a_question_that_gets_no_answer_says_why() {
    for (refusal, code) in [
        (ChangeRefusal::NotMadeHere, ProblemCode::EditNotSupported),
        (ChangeRefusal::NoRoom(NoRoom::Memory), ProblemCode::NoRoom),
        (ChangeRefusal::Fault("a test"), ProblemCode::InternalFault),
    ] {
        for edit in [
            r#"{"action":"copyCells","source":"Data!A1","target":"Data!B1"}"#,
            r#"{"action":"sortRows","target":"Data!A1:B3","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":false}]}"#,
            r#"{"action":"enterText","target":"Data!A1","text":"no number"}"#,
            r#"{"action":"writeCells","target":"Data!A1","styles":{"head":{"font":{"bold":true}}},"cellStyles":[["head"]]}"#,
        ] {
            let mut model = Model {
                refusal: refusal.clone(),
                ..Model::default()
            };
            let result = model.apply_json(&format!("[{edit}]"), &EditOptions::default());

            let codes: Vec<_> = result.problems.iter().map(|problem| problem.code).collect();
            assert_eq!(codes, [code], "{edit}");
        }
    }
}

#[test]
fn the_number_of_cells_is_checked_before_they_are_made() {
    let mut huge = Model {
        size: BlockSize::new(1_048_576, 16_384).unwrap(),
        unsaved_cells_max: usize::MAX,
        ..Model::default().with("s1", (0, 0), "Number(1.0)")
    };
    let mut check = |edits: &str| huge.check_json(edits, &EditOptions::default());

    let whole_sheet = check(r#"[{"action":"writeCells","target":"Data!A:XFD","values":1}]"#);
    let too_many = |edit| {
        let reported = (ProblemCode::TooManyCells, Some(edit));
        move |result: &EditResult| {
            let first = &problems(result)[0];
            assert_eq!((first.0, first.1), reported);
        }
    };
    too_many(0)(&whole_sheet);

    // Together they are too many: 1 million and 19.5 million.
    let two = check(
        r#"[{"action":"writeCells","target":"Data!A1:A1000000","values":1},
            {"action":"writeCells","target":"Data!B1:U975000","values":1}]"#,
    );
    too_many(1)(&two);

    let cleared = check(r#"[{"action":"clearCells","target":"Data!A:XFD"}]"#);
    assert_eq!(cleared.status, EditStatus::Changed);
}

#[test]
fn a_protected_range_refuses_the_list_and_says_why() {
    let edit = r#"[{"action":"writeCells","target":"Data!A1:C4","values":1}]"#;
    let model = Model::default().protect(TOTALS);

    let mut refused = model.clone();
    let result = refused.apply_json(edit, &EditOptions::default());
    let reported = [(ProblemCode::Protected, Some(0), "Data!B2:C2".to_owned())];
    assert_eq!(result.status, EditStatus::Refused);
    assert_eq!(problems(&result), reported);
    assert_eq!(refused, model);

    let problem = &result.problems[0];
    let places: Vec<_> = places_of(problem).iter().map(ToString::to_string).collect();
    assert_eq!(places, ["Data!B2:C2", "Data!B4"]);
    assert_eq!(problem.count, 2);
    assert_eq!(problem.severity, ProblemSeverity::Error);
    assert_eq!(
        problem.message,
        "Data!B2:C2 is in the protected range Totals."
    );
    assert_eq!(
        problem.hint,
        "Write outside Data!B2:C2, or add \"finance\" to the workbook's permissions."
    );
    assert_eq!(
        problem.object.as_ref().unwrap().name.as_deref(),
        Some("Totals")
    );
}

#[test]
fn a_protected_range_is_left_out_or_opened_by_its_permission() {
    let edit = r#"[{"action":"writeCells","target":"Data!A1:C4","values":1}]"#;
    let model = Model::default().protect(TOTALS);

    let mut skipped = model.clone();
    let partly = skipped.apply_json(edit, &skipping());
    assert_eq!(partly.status, EditStatus::Changed);
    assert_eq!(
        problems(&partly),
        [(ProblemCode::Protected, Some(0), "Data!B2:C2".to_owned())]
    );
    let mut left_out = partly.problems.iter();
    assert!(left_out.all(|problem| problem.severity == ProblemSeverity::Warning));
    assert_eq!(skipped.cells.len(), 9);

    let mut allowed = model;
    let whole = allowed.apply_json(edit, &with_permission("finance"));
    assert_eq!(whole.status, EditStatus::Changed);
    assert!(problems(&whole).is_empty());
    assert_eq!(allowed.cells.len(), 12);
}

#[test]
fn a_range_without_a_permission_is_closed_to_everyone() {
    let mut model = Model::default().protect(r#"{"id":"r1","areas":["A1"]}"#);
    let edit = r#"[{"action":"clearCells","target":"Data!A1"}]"#;

    let result = model.apply_json(edit, &with_permission("finance"));
    assert_eq!(result.status, EditStatus::Refused);
    assert_eq!(
        result.problems[0].hint,
        "Write outside Data!A1. The range has no permission, so nobody can change it."
    );
}

#[test]
fn an_edit_that_changes_nothing_says_so() {
    let model = Model::default().with("s1", (0, 0), "Number(1.0)");

    let mut same = model.clone();
    let blank = r#"{"action":"clearCells","target":"Data!B:F"}"#;
    let result = same.apply_json(
        &format!("[{},{blank}]", write("Data!A1", "1")),
        &EditOptions::default(),
    );
    assert_eq!(result.status, EditStatus::Unchanged);
    assert_eq!(
        problems(&result),
        [
            (ProblemCode::NoChange, Some(0), "Data!A1".to_owned()),
            (ProblemCode::NoChange, Some(1), "Data!B:F".to_owned()),
        ]
    );
    assert_eq!(same, model);

    // The second edit repeats what the cell holds now, but not what the first
    // one leaves there.
    let mut back = model.clone();
    let there_and_back = format!("[{},{}]", write("Data!A1", "2"), write("Data!A1", "1"));
    let result = back.apply_json(&there_and_back, &EditOptions::default());
    assert_eq!(result.status, EditStatus::Changed);
    assert_eq!(back.cells, model.cells);
}

#[test]
fn writing_over_a_cell_that_is_not_loaded_always_counts() {
    let mut model = Model {
        not_loaded: BTreeSet::from([("s1".to_owned(), 0, 0)]),
        ..Model::default()
    };

    // Taken for blank, it would hold this already.
    let edit = r#"[{"action":"writeCells","target":"Data!A1","values":null}]"#;
    let result = model.apply_json(edit, &EditOptions::default());
    assert_eq!(result.status, EditStatus::Changed);
    assert!(model.not_loaded.is_empty());
}

#[test]
fn a_whole_column_or_row_ends_with_the_sheet() {
    let mut model = Model::default();
    let edits = format!(
        "[{},{},{}]",
        write("Data!B:B", "1"),
        write("Data!3:3", "2"),
        clear("Data!A7:C20")
    );

    let result = model.apply_json(&edits, &EditOptions::default());
    assert_eq!(written(&result), ["Data!B1:B8", "Data!A3:F3", "Data!A7:C8"]);
    assert_eq!(model.cells.len(), 6 + 6 - 1);
}

#[test]
fn no_values_change_nothing() {
    let model = Model::default().with("s1", (0, 0), "Number(1.0)");
    let mut edited = model.clone();

    let result = edited.apply_json(
        &format!("[{}]", write("Data!A1", "[]")),
        &EditOptions::default(),
    );
    assert_eq!(result.status, EditStatus::Unchanged);
    assert_eq!(
        problems(&result),
        [(ProblemCode::NoChange, Some(0), "Data!A1".to_owned())]
    );
    assert_eq!(edited, model);
}

/// A short edit must not take a gigabyte.
#[test]
fn one_value_is_stored_once_for_all_its_cells() {
    let text_count = |values: &str| {
        let edits = format!("[{}]", write("Data!A1:F8", values));
        let options = EditOptions::default();
        let mut list = PlannedList::default();
        let mut model = Model::default();
        let planner = &mut Planner {
            workbook: &mut model.in_steps(),
            options: &options,
            list: &mut list,
        };
        for edit in edits_from_json(&edits).unwrap() {
            planner.plan(0, edit);
        }
        let Change::Cells(CellChange::Block { cells: placed, .. }) = list.changes[0].change()
        else {
            panic!("a write");
        };

        let cells = placed.block().content().unwrap().columns().flatten();
        let texts: BTreeSet<_> = cells
            .map(|cell| match cell {
                BlockCell::Text(text) => text.as_ptr(),
                BlockCell::Formula(formula) => formula.text().as_ptr(),
                BlockCell::Blank
                | BlockCell::Number(_)
                | BlockCell::Bool(_)
                | BlockCell::Error(_)
                | BlockCell::NotLoaded => panic!("{cell:?}"),
            })
            .collect();
        texts.len()
    };

    assert_eq!(text_count("\"a long text\""), 1);
    assert_eq!(text_count(r#"{"formula":"=1+1"}"#), 1);
    assert_eq!(text_count(r#"{"formula":"=@"}"#), 48);
}

/// 48 cells with a text of six or seven bytes each fit, four times that doesn't.
#[test]
fn the_texts_of_filled_formulas_add_up_over_the_list() {
    let fill = write("Data!A1:F8", r#"{"formula":"=@"}"#);
    let clear_all = clear("Data!A1:F8");
    let options = EditOptions::default();

    let one = Model::default().apply_json(&format!("[{fill}]"), &options);
    assert_eq!(one.status, EditStatus::Changed);

    // Cleared in between, so that each fill changes the cells.
    let list = format!("{fill},{clear_all}");
    let four =
        Model::default().apply_json(&format!("[{}]", [list.as_str(); 4].join(",")), &options);
    assert_eq!(problems(&four)[0].0, ProblemCode::TooManyCells);
}

#[test]
fn a_spill_can_be_cleared_through_several_areas() {
    let mut model = Model {
        spill: Some(area((0, 0), (4, 0))),
        ..Model::default().with("s1", (0, 0), "=@")
    };

    let edits = format!("[{}]", clear("Data!A2:A5,Data!A1"));
    let result = model.apply_json(&edits, &EditOptions::default());
    assert_eq!(result.status, EditStatus::Changed);
}

/// B2 is open. The other cells have no format, so they are locked.
#[test]
fn a_protected_sheet_closes_its_locked_cells_and_asks_for_formats_by_itself() {
    let protected = |allowed: &str| Model {
        sheet_protection: Some(from_json(allowed).unwrap()),
        unlocked: Some(area((1, 1), (1, 1))),
        ..Model::default()
    };
    let bold = r#"{"action":"setCellStyle","target":"Data!B2","style":{"font":{"bold":true}}}"#;

    let model = protected("{}");
    let ask = |model: &Model, edit: &str| {
        let options = EditOptions::default();
        problems(&model.clone().apply_json(&format!("[{edit}]"), &options))
    };
    let refused_at = |cell: &str| [(ProblemCode::ProtectedSheet, Some(0), cell.to_owned())];
    assert_eq!(ask(&model, &write("Data!A1", "1")), refused_at("Data!A1"));
    assert_eq!(ask(&model, &clear("Data!A1")), refused_at("Data!A1"));
    assert_eq!(ask(&model, bold), refused_at("Data!B2"));
    assert_eq!(ask(&model, &write("Data!B2", "1")), []);
    let clear_format =
        |cell: &str| format!(r#"{{"action":"clearCells","target":"{cell}","parts":["styles"]}}"#);
    assert_eq!(ask(&model, &clear_format("Data!B2")), []);
    assert_eq!(ask(&model, &clear_format("Data!A1")), refused_at("Data!A1"));

    let formats = protected(r#"{"allowsFormattingCells":true}"#);
    assert_eq!(ask(&formats, bold), []);
}
