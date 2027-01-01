use std::cell::Cell;

use sheetwrite_base::{Axis, LineShift, Lines, Row, Shift};

use crate::document::recorded_edits::{edit, objects};
use crate::document::DocumentChanges;
use crate::formula::a1_text::A1Text;
use crate::formula::{FormulaReference, FormulaReferences};
use crate::ids::SheetId;
use crate::json_answers::document_as_changes;
use crate::moved_cells::MovedCells;
use crate::object::change::ObjectChanges;
use crate::tabs::TabChange;
use crate::{Document, SheetKind, SheetName, SheetVisibility, Tab};

#[derive(Default)]
struct CountedReads {
    count: Cell<usize>,
}

impl FormulaReferences for CountedReads {
    fn with_references(
        &self,
        formula: &str,
        replace: &mut dyn FnMut(FormulaReference) -> Option<FormulaReference>,
    ) -> String {
        self.count.set(self.count.get() + 1);
        A1Text.with_references(formula, replace)
    }

    fn sorted_formula(&self, formula: &str, from: Row, to: Row) -> String {
        A1Text.sorted_formula(formula, from, to)
    }
}

fn three_sheets() -> Document {
    Document::with_sheets(&["s1", "Other", "Third"])
}

fn name(id: &str, target: &str) -> String {
    format!(r#"{{"type":"name","put":{{"id":"{id}","name":"Name.{id}","target":{{{target}}}}}}}"#)
}

fn rule(sheet_id: &str, id: &str, formula: &str) -> String {
    format!(
        r#"{{"type":"validationRule","sheetId":"{sheet_id}","put":{{"id":"{id}","areas":["B2:B9"],"condition":{{"formula":"{formula}"}},"alert":{{"style":"stop"}}}}}}"#
    )
}

/// An inserted row costs what reads its sheet, not what the workbook holds.
#[test]
fn formulas_that_name_other_sheets_are_not_read_again() {
    let reads = [100, 200, 400].map(|unrelated| {
        let mut changes: Vec<_> = (0..unrelated)
            .map(|number| {
                name(
                    &format!("u{number}"),
                    r#""formula":"=SUM(Third!$A$1:$A$9)""#,
                )
            })
            .collect();
        changes.push(name("own", r#""formula":"=SUM(s1!$A$1:$A$9)""#));

        let mut document = three_sheets();
        document
            .change_from_json(&format!("[{}]", changes.join(",")))
            .unwrap();

        let sheet_id = SheetId::new("s1").unwrap();
        let row = Lines::between(Axis::Row, 3, 3).unwrap();
        let moved = MovedCells::on_sheet(&sheet_id, Shift::Lines(LineShift::Insert(row)));
        let mut insert = |formulas: &CountedReads| {
            document
                .move_objects(&moved, ObjectChanges::default(), formulas)
                .unwrap();
        };

        let (first, second) = (CountedReads::default(), CountedReads::default());
        insert(&first);
        insert(&second);
        assert!(first.count.get() > unrelated, "the first edit reads all");
        second.count.get()
    });

    assert!(reads[0] < 10, "{reads:?}");
    assert_eq!(reads, [reads[0]; 3]);
}

/// Each step is an edit, or changes to objects. After each, the document must be
/// the same as one that has no index yet.
#[test]
fn an_edit_finds_every_object_that_names_its_sheet() {
    let cells = |sheet_id: &str, area: &str| {
        format!(r#""cells":{{"sheetId":"{sheet_id}","area":"{area}"}}"#)
    };
    let steps = [
        name("a", &cells("s1", "B2:B6")),
        name("b", r#""formula":"=SUM(s1!$B$2:$B$6)+Other!$C$3""#),
        rule("Third", "r", "=B2>s1!$B$4"),
        "insert rows 3:4".to_owned(),
        // Now it names another sheet.
        name("a", &cells("Other", "B2:B6")),
        rule("Third", "r", "=B2>Other!$B$4"),
        "insert rows 3:3".to_owned(),
        "Other: insert rows 3:3".to_owned(),
        // And back again, in one change with a new one.
        format!(
            "{},{}",
            name("a", &cells("s1", "B2:B6")),
            name("c", r#""formula":"=s1!$B$5""#)
        ),
        "delete rows 2:2".to_owned(),
        "cut B1:B9 to Other!D1".to_owned(),
        "Other: insert rows 2:2".to_owned(),
        r#"{"type":"name","remove":"a"}"#.to_owned(),
        "Other: delete rows 1:1".to_owned(),
        "insert columns A:A".to_owned(),
    ];

    let mut document = three_sheets();
    for step in steps {
        let mut without_index = three_sheets();
        without_index
            .change_from_json(&document_as_changes(&document))
            .unwrap();

        for each in [&mut document, &mut without_index] {
            if step.starts_with('{') {
                each.change_from_json(&format!("[{step}]")).unwrap();
            } else {
                edit(each, &step).unwrap();
            }
        }

        assert_eq!(objects(&document), objects(&without_index), "{step}");
    }
}

/// Like the engine, it gives no reference to a sheet that doesn't exist.
struct ExistingSheets(Vec<SheetId>);

impl FormulaReferences for ExistingSheets {
    fn with_references(
        &self,
        formula: &str,
        replace: &mut dyn FnMut(FormulaReference) -> Option<FormulaReference>,
    ) -> String {
        A1Text.with_references(formula, &mut |reference| {
            let is_missing = matches!(&reference.sheet_id, Some(id) if !self.0.contains(id));
            if is_missing {
                Some(reference)
            } else {
                replace(reference)
            }
        })
    }

    fn sorted_formula(&self, formula: &str, from: Row, to: Row) -> String {
        A1Text.sorted_formula(formula, from, to)
    }
}

#[test]
fn a_formula_follows_a_sheet_that_came_after_it() {
    let [first, late] = ["s1", "Late"].map(|id| SheetId::new(id).unwrap());
    let row = Shift::Lines(LineShift::Insert(Lines::between(Axis::Row, 0, 0).unwrap()));
    let insert = |document: &mut Document, sheet_id: &SheetId, existing: &[&SheetId]| {
        let formulas = ExistingSheets(existing.iter().copied().cloned().collect());
        let moved = MovedCells::on_sheet(sheet_id, row);
        document
            .move_objects(&moved, ObjectChanges::default(), &formulas)
            .unwrap();
    };

    let mut document = Document::with_sheets(&["s1"]);
    document
        .change_from_json(&format!("[{}]", name("n", r#""formula":"=Late!$B$5""#)))
        .unwrap();
    insert(&mut document, &first, &[&first]);

    document
        .change_as_this_person(DocumentChanges {
            tabs: vec![TabChange::Add {
                place: 1,
                tab: Tab {
                    sheet_id: late.clone(),
                    name: SheetName::new("Late").unwrap(),
                    visibility: SheetVisibility::Visible,
                    kind: SheetKind::Worksheet,
                    color: None,
                },
            }],
            ..DocumentChanges::default()
        })
        .unwrap();
    insert(&mut document, &late, &[&first, &late]);

    assert!(document_as_changes(&document).contains("=Late!$B$6"));
}
