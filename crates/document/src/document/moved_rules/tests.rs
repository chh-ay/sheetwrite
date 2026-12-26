use std::collections::BTreeMap;

use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Row;

use super::super::recorded_edits::{area, cell, edit, empty_document, objects, sheet};
use super::super::Document;
use crate::address::areas::Areas;
use crate::cells::formula::a1_text::A1Text;
use crate::cells::formula::Formula;
use crate::cells::formula::FormulaReferences;
use crate::document::ids::ObjectScope;
use crate::document::object::change::ObjectChange;
use crate::document::object::change::ObjectChanges;
use crate::document::object::refusal::ObjectRefusal;
use crate::document::object::DocumentObject;
use crate::document::object_type::ObjectType;
use crate::document::on_demand_object::OnDemandObject;
use crate::record::from_json;

/// Sheet, areas and formula of a rule.
type Rule = (&'static str, &'static str, &'static str);

/// A name, the rules, the edits, and the rules that Excel has afterwards. Excel
/// writes a formula for the first cell of the smallest rectangle around the areas.
type Recorded = (
    &'static str,
    &'static [Rule],
    &'static [&'static str],
    &'static [Rule],
);

/// Recorded in Excel 16.0 (build 20625) with conditional formats and with
/// validation rules.
const RECORDED: &[Recorded] = &[
    (
        "insert_inside",
        &[("s1", "A2:A9", "=$B4>C$1")],
        &["insert rows 5:6"],
        &[("s1", "A2,A7:A11", "=$B4>C$1"), ("s1", "A3:A6", "=$B7>C$1")],
    ),
    (
        "delete_inside",
        &[("s1", "A2:A9", "=$B4>C$1")],
        &["delete rows 5:6"],
        &[
            ("s1", "A2,A5:A7", "=$B4>C$1"),
            ("s1", "A3:A4", "=#REF!>C$1"),
        ],
    ),
    (
        "insert_then_delete",
        &[("s1", "A2:A9", "=$B4>C$1")],
        &["insert rows 5:6", "delete rows 5:6"],
        &[("s1", "A2:A9", "=$B4>C$1")],
    ),
    (
        "insert_twice",
        &[("s1", "A2:A9", "=$B2>C$1")],
        &["insert rows 5:5", "insert rows 5:5"],
        &[("s1", "A2:A11", "=$B2>C$1")],
    ),
    (
        "insert_own_row_formula",
        &[("s1", "A2:A9", "=$B2>C$1")],
        &["insert rows 5:6"],
        &[("s1", "A2:A11", "=$B2>C$1")],
    ),
    (
        "insert_at_first_row",
        &[("s1", "A2:A9", "=$B2>C$1")],
        &["insert rows 2:2"],
        &[("s1", "A3:A10", "=$B3>C$1")],
    ),
    (
        "insert_below_last_row",
        &[("s1", "A2:A9", "=$B2>C$1")],
        &["insert rows 10:10"],
        &[("s1", "A2:A10", "=$B2>C$1")],
    ),
    (
        "insert_looks_up",
        &[("s1", "A4:A9", "=$B2>C$1")],
        &["insert rows 6:6"],
        &[
            ("s1", "A4:A6,A9:A10", "=$B2>C$1"),
            ("s1", "A7:A8", "=$B4>C$1"),
        ],
    ),
    (
        "delete_looks_up",
        &[("s1", "A4:A9", "=$B2>C$1")],
        &["delete rows 5:5"],
        &[
            ("s1", "A4,A7:A8", "=$B2>C$1"),
            ("s1", "A5", "=$B4>C$1"),
            ("s1", "A6", "=#REF!>C$1"),
        ],
    ),
    (
        "first_area_deleted",
        &[("s1", "A2:A3,A8:A9", "=$B2>C$1")],
        &["delete rows 2:3"],
        &[("s1", "A6:A7", "=$B6>C$1")],
    ),
    (
        "first_row_deleted",
        &[("s1", "A2:A9", "=$B2>C$1")],
        &["delete rows 2:2"],
        &[("s1", "A2:A8", "=$B2>C$1")],
    ),
    (
        "first_row_deleted_down",
        &[("s1", "A2:A9", "=$B4>C$1")],
        &["delete rows 2:2"],
        &[("s1", "A2:A8", "=$B4>C$1")],
    ),
    (
        "lower_area_first",
        &[("s1", "A8:A9,A2:A3", "=$B8>C$1")],
        &["insert rows 5:5"],
        &[("s1", "A9:A10,A2:A3", "=$B2>C$1")],
    ),
    (
        "right_area_first",
        &[("s1", "D3:D4,A6:A7", "=$E3>C$1")],
        &["insert rows 5:5"],
        &[("s1", "D3:D5,A7:A8", "=$E3>XFD$1")],
    ),
    (
        "all_deleted",
        &[("s1", "A2:A9", "=$B2>C$1")],
        &["delete rows 2:9"],
        &[],
    ),
    (
        "absolute_cell_deleted",
        &[("s1", "A2:A9", "=$B$12>1")],
        &["delete rows 12:12"],
        &[("s1", "A2:A9", "=#REF!>1")],
    ),
    (
        "absolute_range_shrinks",
        &[("s1", "A2:A9", "=SUM($B$10:$B$14)>1")],
        &["delete rows 12:12"],
        &[("s1", "A2:A9", "=SUM($B$10:$B$13)>1")],
    ),
    (
        "read_cell_cut",
        &[("s1", "A2:A9", "=$B$12>1")],
        &["cut B12 to H3"],
        &[("s1", "A2:A9", "=$H$3>1")],
    ),
    (
        "one_read_cell_cut",
        &[("s1", "A2:A9", "=$B2>1")],
        &["cut B5 to H3"],
        &[("s1", "A2:A4,A6:A9", "=$B2>1"), ("s1", "A5", "=$H3>1")],
    ),
    (
        "cut_middle",
        &[("s1", "A2:A9", "=$B2>C$1")],
        &["cut A4:A5 to F9"],
        &[
            ("s1", "A2:A3,A6:A9", "=$B2>C$1"),
            ("s1", "F9:F10", "=$B4>C$1"),
        ],
    ),
    (
        "cut_whole",
        &[("s1", "A2:A9", "=$B2>C$1")],
        &["cut A2:A9 to F3"],
        &[("s1", "F3:F10", "=$B2>C$1")],
    ),
    (
        "cut_with_read_cells",
        &[("s1", "A2:A9", "=$B2>C$1")],
        &["cut A4:B5 to F9"],
        &[
            ("s1", "A2:A3,A6:A9", "=$B2>C$1"),
            ("s1", "F9:F10", "=$G9>C$1"),
        ],
    ),
    (
        "cut_to_other_sheet",
        &[("s1", "A2:A9", "=$B2>C$1")],
        &["cut A4:A5 to Other!F9"],
        &[
            ("s1", "A2:A3,A6:A9", "=$B2>C$1"),
            ("Other", "F9:F10", "=$B9>H$1"),
        ],
    ),
    (
        "cut_plain_onto_middle",
        &[("s1", "A2:A9", "=$B2>C$1")],
        &["cut F3:F4 to A4"],
        &[("s1", "A2:A9", "=$B2>C$1")],
    ),
    (
        "shift_cells_down",
        &[("s1", "A2:B9", "=$C2>1")],
        &["insert A4:A5 down"],
        &[
            ("s1", "A2:B3,B4:B9,A4:A5", "=$C2>1"),
            ("s1", "A6:A11", "=$C4>1"),
        ],
    ),
    (
        "shift_cells_up",
        &[("s1", "A2:B9", "=$C2>1")],
        &["delete A4:A5 up"],
        &[
            ("s1", "A2:B3,B6:B9,B4:B5", "=$C2>1"),
            ("s1", "A4:A7", "=$C6>1"),
        ],
    ),
    (
        "shift_cells_right",
        &[("s1", "A2:B9", "=$C2>1")],
        &["insert A4:A5 right"],
        &[("s1", "A2:B3,A6:B9", "=$C2>1"), ("s1", "B4:C5", "=$D4>1")],
    ),
    (
        "insert_column",
        &[("s1", "A2:D5", "=B2>C$1")],
        &["insert columns C:C"],
        &[
            ("s1", "A2:A5", "=B2>D$1"),
            ("s1", "D2:E5", "=E2>F$1"),
            ("s1", "B2:C5", "=D2>E$1"),
        ],
    ),
    (
        "delete_column",
        &[("s1", "A2:D5", "=B2>1")],
        &["delete columns C:C"],
        &[("s1", "A2:A5,C2:C5", "=B2>1"), ("s1", "B2:B5", "=#REF!>1")],
    ),
    (
        "insert_both_ways",
        &[("s1", "A2:D7", "=B3>1")],
        &["insert rows 4:4", "insert columns C:C"],
        &[
            ("s1", "A2,D5:E8,A5:A8,D2:E2", "=B3>1"),
            ("s1", "B2:C2,B5:C8", "=D3>1"),
            ("s1", "A3:A4,D3:E4", "=B5>1"),
            ("s1", "B3:C4", "=D5>1"),
        ],
    ),
    (
        "row_moved_inside",
        &[("s1", "A2:A9", "=$B2>C$1")],
        &["move rows 4:4 before 8"],
        &[("s1", "A2:A9", "=$B2>C$1")],
    ),
    (
        "row_moved_inside_down",
        &[("s1", "A2:A9", "=$B4>C$1")],
        &["move rows 4:4 before 8"],
        &[
            ("s1", "A4,A8:A9", "=$B6>C$1"),
            ("s1", "A3", "=$B4>C$1"),
            ("s1", "A7", "=$B5>C$1"),
            ("s1", "A2", "=$B7>C$1"),
            ("s1", "A5:A6", "=$B8>C$1"),
        ],
    ),
    (
        "rows_moved_out",
        &[("s1", "A2:A9", "=$B2>C$1")],
        &["move rows 3:4 before 13"],
        &[("s1", "A11:A12,A2:A7", "=$B2>C$1")],
    ),
    (
        "row_moved_in",
        &[("s1", "A2:A9", "=$B2>C$1")],
        &["move rows 13:13 before 5"],
        &[("s1", "A2:A4,A6:A10", "=$B2>C$1")],
    ),
    (
        "sorted",
        &[("s1", "A2:A5", "=$B2>C$1")],
        &["sort A2:B9"],
        &[("s1", "A2:A5", "=$B2>C$1")],
    ),
    (
        "other_sheet_insert",
        &[("s1", "A2:A9", "=Other!$A2>1")],
        &["Other: insert rows 5:5", "Other: delete rows 5:5"],
        &[("s1", "A2:A9", "=Other!$A2>1")],
    ),
    (
        "source_grows",
        &[("s1", "A2:A9", "=$H$2:$H$5")],
        &["insert rows 3:3"],
        &[("s1", "A2:A10", "=$H$2:$H$6")],
    ),
    (
        "source_cut",
        &[("s1", "A2:A9", "=$H$2:$H$5")],
        &["cut H2:H5 to J2"],
        &[("s1", "A2:A9", "=$J$2:$J$5")],
    ),
    (
        "source_deleted",
        &[("s1", "A2:A9", "=$H$12:$H$13")],
        &["delete rows 12:13"],
        &[("s1", "A2:A9", "=#REF!")],
    ),
    (
        "cut_rule_onto_rule",
        &[("s1", "A2:A9", "=$B2>4"), ("s1", "F2:F9", "=$B2>7")],
        &["cut F3:F4 to A5"],
        &[
            ("s1", "A2:A9", "=$B2>4"),
            ("s1", "F5:F9,F2", "=$B2>7"),
            ("s1", "A5:A6", "=$B3>7"),
        ],
    ),
    (
        "cut_rule_onto_same",
        &[("s1", "A2:A9", "=$B2>4")],
        &["cut A3:A4 to A7"],
        &[("s1", "A5:A6,A9,A2", "=$B2>4"), ("s1", "A7:A8", "=$B3>4")],
    ),
    (
        "cut_plain_cells_onto_rule",
        &[("s1", "A2:A5", "=$B2>0")],
        &["cut A6:A7 to A2"],
        &[("s1", "A2:A5", "=$B2>0")],
    ),
    (
        "cut_rule_and_plain_cell_onto_rule",
        &[("s1", "A2:A5", "=$B2>0")],
        &["cut A5:A6 to A2"],
        &[("s1", "A2", "=$B5>0"), ("s1", "A4", "=$B4>0")],
    ),
    (
        "cut_rule_and_plain_cells_onto_rule",
        &[("s1", "A2:A6", "=A2>0")],
        &["cut A6:A8 to A2"],
        &[("s1", "A5,A2", "=A2>0")],
    ),
    (
        "cut_rule_onto_other",
        &[("s1", "A2:A9", "=$B2>4"), ("Other", "A2:A9", "=$B2>7")],
        &["cut A3:A4 to Other!A5"],
        &[
            ("s1", "A2,A5:A9", "=$B2>4"),
            ("Other", "A2:A4,A7:A9", "=$B2>7"),
            ("Other", "A5:A6", "=$B5>4"),
        ],
    ),
    (
        "read_cell_to_other",
        &[("s1", "A2:A9", "=$B$12>1")],
        &["cut B12 to Other!H3"],
        &[("s1", "A2:A9", "=Other!$H$3>1")],
    ),
    (
        "one_read_cell_to_other",
        &[("s1", "A2:A9", "=$B2>1")],
        &["cut B5 to Other!H3"],
        &[
            ("s1", "A2:A4,A6:A9", "=$B2>1"),
            ("s1", "A5", "=Other!$H3>1"),
        ],
    ),
    (
        "read_area_part_to_other",
        &[("s1", "A2:A9", "=SUM($B$10:$B$13)>1")],
        &["cut B12:B13 to Other!H3"],
        &[("s1", "A2:A9", "=SUM($B$10:$B$11)>1")],
    ),
    (
        "own_name_to_other",
        &[("s1", "A2:A9", "=s1!$B$1>1")],
        &["cut A4:A5 to Other!F9"],
        &[
            ("s1", "A2:A3,A6:A9", "=$B$1>1"),
            ("Other", "F9:F10", "=$B$1>1"),
        ],
    ),
    (
        "absolute_to_other",
        &[("s1", "A2:A9", "=$B$1>1")],
        &["cut A4:A5 to Other!F9"],
        &[
            ("s1", "A2:A3,A6:A9", "=$B$1>1"),
            ("Other", "F9:F10", "=$B$1>1"),
        ],
    ),
    (
        "other_name_to_other",
        &[("s1", "A2:A9", "=Other!$B2>1")],
        &["cut A4:A5 to Other!F9"],
        &[
            ("s1", "A2:A3,A6:A9", "=Other!$B2>1"),
            ("Other", "F9:F10", "=$B9>1"),
        ],
    ),
    (
        "clamped_end",
        &[("s1", "A2:A9", "=SUM($B2:$B4)>1")],
        &["delete rows 6:7"],
        &[
            ("s1", "A2:A3,A6:A7", "=SUM($B2:$B4)>1"),
            ("s1", "A4:A5", "=SUM($B4:$B5)>1"),
        ],
    ),
    (
        "clamped_start",
        &[("s1", "A6:A9", "=SUM($B3:$B5)>1")],
        &["delete rows 4:5"],
        &[
            ("s1", "A7", "=SUM($B4:$B6)>1"),
            ("s1", "A4:A6", "=SUM($B3:$B3)>1"),
        ],
    ),
    (
        "same_twice_insert",
        &[("s1", "A2:A4", "=$B2>4"), ("s1", "A5:A9", "=$B5>4")],
        &["insert rows 1:1"],
        &[("s1", "A3:A5", "=$B3>4"), ("s1", "A6:A10", "=$B6>4")],
    ),
    (
        "same_twice_apart_insert",
        &[("s1", "A2:A4", "=$B2>4"), ("s1", "A7:A9", "=$B7>4")],
        &["insert rows 3:3"],
        &[("s1", "A2:A5", "=$B2>4"), ("s1", "A8:A10", "=$B8>4")],
    ),
    (
        "wraps_around",
        &[("s1", "B2:B9", "=A2>4")],
        &["delete columns A:A"],
        &[("s1", "A2:A9", "=#REF!>4")],
    ),
    (
        "first_goes_wraps",
        &[("s1", "D3:D4,B6:B7", "=B3>4")],
        &["delete rows 3:4"],
        &[("s1", "B4:B5", "=XFD4>4")],
    ),
    (
        "insert_two_below_last",
        &[("s1", "A2:A9", "=$B2>4")],
        &["insert rows 10:11"],
        &[("s1", "A2:A11", "=$B2>4")],
    ),
    (
        "insert_right_of_last",
        &[("s1", "A2:A9", "=$B2>4")],
        &["insert columns B:B"],
        &[("s1", "A2:B9", "=$C2>4")],
    ),
    (
        "insert_between_two",
        &[("s1", "A2:A4", "=$B2>4"), ("s1", "A5:A9", "=$B5>7")],
        &["insert rows 5:5"],
        &[("s1", "A2:A5", "=$B2>4"), ("s1", "A6:A10", "=$B6>7")],
    ),
    (
        "shift_below_last",
        &[("s1", "A2:A9", "=$B2>4")],
        &["insert A10:A11 down"],
        &[("s1", "A2:A11", "=$B2>4")],
    ),
];

fn areas(names: &str) -> Areas {
    Areas::new(names.split(',').map(area).collect()).unwrap()
}

fn rule(object_type: ObjectType, number: usize, (_, at, formula): Rule) -> DocumentObject {
    let json = if object_type == ObjectType::ValidationRule {
        format!(
            r#"{{"id":"r{number}","areas":["A1"],"condition":{{"formula":"{formula}"}},"alert":{{"style":"stop"}}}}"#
        )
    } else {
        format!(
            r#"{{"id":"r{number}","areas":["A1"],"priority":{number},"condition":{{"formula":"{formula}"}}}}"#
        )
    };

    if object_type == ObjectType::ValidationRule {
        let mut read: crate::rule::ValidationRule = from_json(&json).unwrap();
        read.areas = areas(at);
        OnDemandObject::ValidationRule(Box::new(read)).into()
    } else {
        let mut read: crate::rule::ConditionalFormat = from_json(&json).unwrap();
        read.areas = areas(at);
        OnDemandObject::ConditionalFormat(Box::new(read)).into()
    }
}

fn with_rules(object_type: ObjectType, rules: &[Rule]) -> Document {
    let put = rules
        .iter()
        .enumerate()
        .map(|(position, recorded)| ObjectChange::Put {
            scope: ObjectScope::Sheet(sheet(recorded.0)),
            object: rule(object_type, position + 1, *recorded),
        });

    let mut document = empty_document();
    document
        .change_as_this_person(ObjectChanges::new(put.collect()).unwrap().into())
        .unwrap();
    document
}

/// The formulas that apply to each cell, as that cell sees them.
type FormulasByCell = BTreeMap<(String, CellPos), Vec<String>>;

fn add_cells(
    by_cell: &mut FormulasByCell,
    sheet_name: &str,
    at: &Areas,
    from: CellPos,
    formula: &str,
) {
    let formulas: &dyn FormulaReferences = &A1Text;
    // Written once more, so that `$B3:$B3` and `$B3` are the same.
    let elsewhere = cell("Z99");
    let typed = Formula::new(formula).unwrap();
    let written = Formula::new(&formulas.formula_in(&typed, from, elsewhere)).unwrap();

    for row in 0..30 {
        for column in 0..12 {
            let place = CellPos {
                row: Row::new(row).unwrap(),
                col: Col::new(column).unwrap(),
            };

            if at.as_slice().iter().any(|covered| covered.contains(place)) {
                let seen = formulas.formula_in(&written, elsewhere, place);
                let text = seen.replace(&format!("{sheet_name}!"), "");
                let there = by_cell.entry((sheet_name.to_owned(), place)).or_default();
                there.push(text);
                there.sort();
            }
        }
    }
}

fn rules_by_cell(document: &Document) -> (usize, FormulasByCell) {
    let mut by_cell = BTreeMap::new();
    let all = objects(document);
    for (scope, object) in &all {
        let at = object.rule_areas().unwrap();
        let mut formula = String::new();
        object.with_formulas(None, &mut |own| {
            own.as_str().clone_into(&mut formula);
            own.clone()
        });
        let ObjectScope::Sheet(sheet_id) = scope else {
            panic!("a rule without a sheet");
        };

        add_cells(
            &mut by_cell,
            sheet_id.as_str(),
            at,
            at.first_cell(),
            &formula,
        );
    }

    (all.len(), by_cell)
}

fn around(at: &Areas) -> CellPos {
    let firsts = at.as_slice().iter().map(|area| area.first());

    firsts
        .reduce(|one, other| CellPos {
            row: one.row.min(other.row),
            col: one.col.min(other.col),
        })
        .unwrap()
}

#[test]
fn rules_follow_moved_cells_as_in_excel() {
    let mut wrong = Vec::new();
    for object_type in [ObjectType::ConditionalFormat, ObjectType::ValidationRule] {
        for (name, rules, edits, recorded) in RECORDED {
            let mut document = with_rules(object_type, rules);
            for words in *edits {
                edit(&mut document, words).unwrap();
            }

            let mut expected = BTreeMap::new();
            for (sheet_name, names, formula) in *recorded {
                let at = areas(names);
                add_cells(&mut expected, sheet_name, &at, around(&at), formula);
            }

            let (count, found) = rules_by_cell(&document);
            // Excel joins equal validation rules when it saves.
            let is_right_count = if object_type == ObjectType::ConditionalFormat {
                count == recorded.len()
            } else {
                count <= recorded.len()
            };
            if found != expected || !is_right_count {
                wrong.push(format!(
                    "{name} {object_type:?}: {count} rules {found:?}\n  Excel: {expected:?}"
                ));
            }
        }
    }

    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_rule_that_would_take_minutes_to_follow_is_refused() {
    let references: Vec<_> = (1..=1_500).map(|row| format!("B{row}")).collect();
    let formula = String::leak(format!("={}", references.join("+")));
    let mut document = with_rules(
        ObjectType::ConditionalFormat,
        &[("s1", "A2:A5000", &*formula)],
    );
    let before = objects(&document);

    assert!(matches!(
        edit(&mut document, "insert rows 3000:3000"),
        Err(ObjectRefusal::TooManyAreas(_))
    ));
    assert_eq!(objects(&document), before);
}

#[test]
fn a_piece_gets_the_lowest_free_id_and_keeps_the_priority() {
    let rules = [("s1", "A2:A9", "=$B4>C$1"), ("s1", "A2:A9", "=$B2>0")];
    let mut document = with_rules(ObjectType::ConditionalFormat, &rules);
    edit(&mut document, "insert rows 5:6").unwrap();

    let formats: Vec<_> = objects(&document)
        .into_iter()
        .map(|(_, object)| {
            let Some(OnDemandObject::ConditionalFormat(format)) = object.on_demand() else {
                panic!("{object:?}");
            };

            let first_cell = format.areas.first_cell();
            (
                format.id.as_str().to_owned(),
                format.priority.get(),
                first_cell,
            )
        })
        .collect();

    // Excel numbers the pieces anew, in an order in which the same cells look the same.
    let expected = [("r1", 1, "A2"), ("r1-2", 1, "A3"), ("r2", 2, "A2")];
    assert_eq!(
        formats,
        expected.map(|(id, priority, first)| (id.to_owned(), priority, cell(first)))
    );
}

struct Random(u64);

impl Random {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % limit
    }
}

/// Without joining, two rules become hundreds. How many there can be depends on
/// the rows that they look ahead.
#[test]
fn a_thousand_edits_leave_few_rules() {
    let rules = [("s1", "A2:A900", "=$B4>C$1"), ("s1", "A2:A900", "=$B2>0")];
    let mut document = with_rules(ObjectType::ConditionalFormat, &rules);
    let mut random = Random(7);
    let mut most = 0;

    for _ in 0..1_000 {
        let first = 3 + random.below(800);
        let last = first + random.below(4);
        let verb = if random.below(2) == 0 {
            "insert"
        } else {
            "delete"
        };
        edit(&mut document, &format!("{verb} rows {first}:{last}")).unwrap();
        most = most.max(objects(&document).len());
    }

    let own_row = objects(&document).into_iter().filter(|(_, object)| {
        matches!(object.on_demand(), Some(OnDemandObject::ConditionalFormat(format)) if format.priority.get() == 2)
    });
    assert_eq!(own_row.count(), 1);
    assert!(most < 60, "{most} rules");
}
