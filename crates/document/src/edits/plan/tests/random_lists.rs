//! Random lists of edits against the same edits made one cell at a time.

use std::collections::BTreeSet;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, CellPos};

use super::super::cells_of;
use super::model::{
    area, clear, number_in, place, skipping, write, Cells, Model, Place, COLUMN_COUNT,
    READS_BY_ROW, READS_THE_NEXT_ROW, ROW_COUNT, TOTALS,
};
use crate::address::A1Reference;
use crate::document::tests::Random;
use crate::edits::apply::{check_edits, EditOptions, OnRefusedCell};
use crate::edits::edit::edits_from_json;
use crate::edits::result::{EditResult, EditStatus};
use crate::formula::Formula;
use crate::ids::SheetId;
use crate::problem::ProblemCode;

/// Locks of the range `r2` for its first cell, C1.
const LOCK_BY_ROW: &str = "=$A1=1";
const LOCK_BY_COLUMN: &str = "=C$1=1";

/// What a list of edits does, worked out one cell at a time.
#[derive(Default)]
struct Expected {
    cells: Cells,
    /// Cells of protected ranges that an edit names.
    skipped: BTreeSet<Place>,
    /// Open cells whose new value a rule refuses, and those it only warns about.
    invalid: BTreeSet<Place>,
    warned: BTreeSet<Place>,
    /// An edit would change a pivot table, or has a formula that can't be read.
    has_fault: bool,
    /// Some allowed cell of some edit differed from what it held then.
    has_change: bool,
    /// Edits on cells that no other edit names, which hold all of it already.
    without_change: BTreeSet<u32>,
    /// Edits that aren't in the list above for certain.
    with_change: BTreeSet<u32>,
}

struct RandomEdit {
    json: String,
    sheet_id: &'static str,
    /// As written; it can go past the end of the sheet.
    area: Area,
    is_clear: bool,
    /// Row by row; one entry when every cell gets the same.
    values: Vec<&'static str>,
}

/// A blank cell, two numbers, a formula with references, and sometimes one that
/// can't be read.
fn random_value(random: &mut Random) -> &'static str {
    match random.below(60) {
        0..=14 => "null",
        15..=34 => "1",
        35..=49 => "2",
        50..=58 => "\"=@\"",
        _ => "\"=(\"",
    }
}

impl RandomEdit {
    fn new(random: &mut Random) -> Self {
        let (sheet_id, name) = if random.below(5) == 0 {
            ("s2", "Other")
        } else {
            ("s1", "Data")
        };
        let first = (random.below(ROW_COUNT), random.below(COLUMN_COUNT));
        let size = (random.below(4), random.below(4));
        let is_whole_column = random.below(8) == 0;
        let is_clear = random.below(4) == 0;
        let is_one_value = is_whole_column || random.below(3) == 0;

        let last_column = (first.1 + size.1).min(COLUMN_COUNT - 1);
        let last_row = (first.0 + size.0).min(ROW_COUNT - 1);
        let area = match (is_whole_column, is_clear) {
            (true, _) => area((0, first.1), (1_048_575, last_column)),
            (false, true) => area(first, (first.0 + size.0, first.1 + size.1)),
            (false, false) => area(first, (last_row, last_column)),
        };
        let target = A1Reference::new(Some(name), area);

        if is_clear {
            return Self {
                json: clear(&target.to_string()),
                sheet_id,
                area,
                is_clear,
                values: Vec::new(),
            };
        }

        let column_count = last_column - first.1 + 1;
        let count = if is_one_value {
            1
        } else {
            (last_row - first.0 + 1) * column_count
        };
        let values: Vec<_> = (0..count).map(|_| random_value(random)).collect();
        let values_json = if is_one_value {
            values.concat()
        } else {
            let chunks = values.chunks(usize_from_u32(column_count));
            let rows: Vec<_> = chunks.map(|row| format!("[{}]", row.join(","))).collect();
            format!("[{}]", rows.join(","))
        };

        Self {
            json: write(&target.to_string(), &values_json),
            sheet_id,
            area,
            is_clear,
            values,
        }
    }

    fn cells(&self) -> impl Iterator<Item = CellPos> + '_ {
        let sheet = area((0, 0), (ROW_COUNT - 1, COLUMN_COUNT - 1));
        cells_of(sheet).filter(|&at| self.area.contains(at))
    }

    /// `Err` for a formula that can't be read.
    fn content_at(&self, at: CellPos) -> Result<Option<String>, ()> {
        let first = self.area.first();
        let column_count = self.area.last().col.index() - first.col.index() + 1;
        let row = at.row.index() - first.row.index();
        let column = at.col.index() - first.col.index();

        let value = match self.values.as_slice() {
            _ if self.is_clear => "null",
            [one] => one,
            all => all[usize_from_u32(row * column_count + column)],
        };
        let is_moved = self.values.len() == 1 && (row, column) != (0, 0);
        match value {
            "null" => Ok(None),
            "\"=@\"" if is_moved => Ok(Some(format!("=@+{row},{column}"))),
            "\"=@\"" => Ok(Some("=@".to_owned())),
            "\"=(\"" => Err(()),
            number => Ok(Some(format!("Number({number}.0)"))),
        }
    }
}

/// A validation rule, and by itself which new contents break it.
struct RandomRule {
    id: &'static str,
    json: &'static str,
    /// With the cells before the list, the cell, its new content as text, and
    /// whether the edit is a clear.
    is_broken: IsBroken,
}

type IsBroken = fn(&Model, CellPos, Option<&str>, bool) -> bool;

const RULES: [RandomRule; 4] = [
    RandomRule {
        id: "ones",
        json: r#"{"id":"ones","areas":["A1:B3","D7:E8"],"alert":{"style":"stop"},"condition":{"list":{"items":{"values":[1]}}}}"#,
        is_broken: |_, at, new, _| {
            let is_inside = area((0, 0), (2, 1)).contains(at) || area((6, 3), (7, 4)).contains(at);
            is_inside && new == Some("Number(2.0)")
        },
    },
    RandomRule {
        id: "small",
        json: r#"{"id":"small","areas":["C2:F5"],"refuseBlank":true,"alert":{"style":"stop"},"condition":{"wholeNumber":{"compare":{"less":2}}}}"#,
        is_broken: |_, at, new, _| {
            area((1, 2), (4, 5)).contains(at) && matches!(new, None | Some("Number(2.0)"))
        },
    },
    RandomRule {
        id: "own",
        json: r#"{"id":"own","areas":["B5:C8"],"refuseBlank":true,"alert":{"style":"stop"},"condition":{"formula":"=B5=1"}}"#,
        is_broken: |_, at, new, is_clear| {
            let is_wrong = new == Some("Number(2.0)") || new.is_none() && !is_clear;
            area((4, 1), (7, 2)).contains(at) && is_wrong
        },
    },
    RandomRule {
        id: "warns",
        json: r#"{"id":"warns","areas":["A1:D8"],"alert":{"style":"warning"},"condition":{"decimal":{"compare":{"equal":"=$F1"}}}}"#,
        is_broken: |model, at, new, _| {
            let held = model.cells.get(&("s1".to_owned(), at.row.index(), 5));
            let bound = held.map_or(Some(0.0), |text| number_in(text));
            let given = new.and_then(number_in);
            at.col.index() < 4 && given.zip(bound).is_some_and(|(one, other)| one != other)
        },
    },
];

/// The ids of the rules that the new content of the cell breaks.
fn broken_rules(model: &Model, edit: &RandomEdit, at: CellPos) -> Vec<&'static str> {
    if edit.sheet_id != "s1" {
        return Vec::new();
    }

    let formula = || Some("=(".to_owned());
    let new = edit.content_at(at).unwrap_or_else(|()| formula());
    let is_used = |id: &str| model.rules.iter().any(|rule| rule.id.as_str() == id);

    RULES
        .iter()
        .filter(|rule| is_used(rule.id))
        .filter(|rule| (rule.is_broken)(model, at, new.as_deref(), edit.is_clear))
        .map(|rule| rule.id)
        .collect()
}

/// The cells that the lock of the range `r2` reads. Empty for a range that is
/// closed as a whole.
fn lock_inputs(model: &Model) -> BTreeSet<Place> {
    let lock = model
        .protected
        .iter()
        .find_map(|range| range.locked_when.as_ref());
    let areas = match lock.map(Formula::as_str) {
        Some(LOCK_BY_ROW) => vec![area((0, 0), (2, 0)), area((4, 0), (7, 0))],
        Some(LOCK_BY_COLUMN) => vec![area((0, 2), (0, 2)), area((0, 4), (0, 5))],
        _ => Vec::new(),
    };

    let cells = areas.into_iter().flat_map(cells_of);
    cells
        .map(|at| ("s1".to_owned(), at.row.index(), at.col.index()))
        .collect()
}

fn expected(model: &Model, edits: &[RandomEdit]) -> Expected {
    let mut expected = Expected {
        cells: model.cells.clone(),
        ..Expected::default()
    };
    let mut named = BTreeSet::new();
    let inputs = lock_inputs(model);
    let mut held_inputs = inputs.iter().filter_map(|place| model.cells.get(place));
    let are_calculated = held_inputs.any(|text| text.starts_with('='));
    // The cells of earlier edits that write something.
    let mut changed: BTreeSet<Place> = BTreeSet::new();

    for (index, edit) in (0..).zip(edits) {
        let sheet_id = SheetId::new(edit.sheet_id).unwrap();
        let mut holds_all = true;
        let mut is_first_on_cells = true;
        let is_lock_unsure = !inputs.is_empty()
            && (are_calculated && !changed.is_empty() || !inputs.is_disjoint(&changed));
        let is_unsure = |at: CellPos| {
            let in_range = area((0, 2), (2, 2)).contains(at) || area((4, 4), (7, 5)).contains(at);
            is_lock_unsure && in_range
        };
        let mut writes_something = false;

        for at in edit.cells() {
            let place = place(&sheet_id, at);
            is_first_on_cells &= named.insert(place.clone());

            if edit.sheet_id == "s1" && (model.is_closed(at) || is_unsure(at)) {
                expected.skipped.insert(place);
                holds_all = false;
                continue;
            }
            let broken = broken_rules(model, edit, at);
            if broken.contains(&"warns") {
                expected.warned.insert(place.clone());
            }
            if broken.iter().any(|id| *id != "warns") {
                expected.invalid.insert(place);
                holds_all = false;
                continue;
            }

            let is_in_pivot = model.pivot.is_some_and(|pivot| pivot.contains(at));
            let Ok(content) = edit.content_at(at) else {
                expected.has_fault = true;
                continue;
            };
            expected.has_fault |= edit.sheet_id == "s1" && is_in_pivot;

            writes_something |=
                model.cells.get(&place) != content.as_ref() || changed.contains(&place);
            let is_there = expected.cells.get(&place) == content.as_ref();
            holds_all &= is_there;
            expected.has_change |= !is_there;
            match content {
                Some(held) => expected.cells.insert(place, held),
                None => expected.cells.remove(&place),
            };
        }

        if writes_something {
            changed.extend(edit.cells().map(|at| place(&sheet_id, at)));
        }

        match (holds_all, is_first_on_cells) {
            (false, _) => expected.with_change.insert(index),
            (true, true) => expected.without_change.insert(index),
            (true, false) => false,
        };
    }

    expected
}

fn random_model(random: &mut Random) -> Model {
    let mut model = Model::default();
    for _ in 0..random.below(40) {
        let sheet = if random.below(4) == 0 { "s2" } else { "s1" };
        let at = (random.below(ROW_COUNT), random.below(COLUMN_COUNT));
        let content = ["Number(1.0)", "Number(1.0)", "Number(2.0)", "=@"];
        let place = usize_from_u32(random.below(4));
        model = model.with(sheet, at, content[place]);
    }

    if random.below(3) > 0 {
        // Locks by row, by column, and one that can't be trusted.
        let locks = [
            "",
            LOCK_BY_ROW,
            LOCK_BY_COLUMN,
            READS_THE_NEXT_ROW,
            READS_BY_ROW,
        ];
        let lock = match locks[usize_from_u32(random.below(5))] {
            "" => String::new(),
            formula => format!(r#","lockedWhen":"{formula}""#),
        };
        let other = format!(r#"{{"id":"r2","areas":["C1:C3","E5:F8"]{lock}}}"#);
        model = model.protect(TOTALS).protect(&other);
        model.knows_same_rows = random.below(2) == 0;
    }
    for rule in &RULES {
        if random.below(3) == 0 {
            model = model.validate(rule.json);
        }
    }
    // One inside a protected range, and one partly outside.
    model.pivot = match random.below(8) {
        0 => Some(area((4, 4), (5, 5))),
        1 => Some(area((1, 1), (1, 3))),
        _ => None,
    };

    model
}

/// The cells that the result names with this code.
fn places_with(codes: &[ProblemCode], result: &EditResult) -> BTreeSet<Place> {
    let sheet_id = SheetId::new("s1").unwrap();
    let skipped = result.problems.as_slice().iter();

    skipped
        .filter(|problem| codes.contains(&problem.code))
        .flat_map(|problem| problem.location.as_ref().unwrap().areas())
        .flat_map(|area| cells_of(*area))
        .map(|at| place(&sheet_id, at))
        .collect()
}

fn assert_as_expected(
    model: &Model,
    json: &str,
    expected: &Expected,
    options: &EditOptions,
) -> EditStatus {
    let mut edited = model.clone();
    let checked = check_edits(edits_from_json(json).unwrap(), &edited, options);
    let result = edited.apply_json(json, options);

    // A refused list leaves the undo list and the revision alone too.
    let is_skipping = options.on_refused_cell == OnRefusedCell::Skip;
    let is_refused = expected.has_fault
        || !is_skipping && !(expected.skipped.is_empty() && expected.invalid.is_empty());
    let status = match (is_refused, expected.has_change) {
        (true, _) => EditStatus::Refused,
        (false, true) => EditStatus::Changed,
        (false, false) => EditStatus::Unchanged,
    };
    assert_eq!(result.status, status, "{json}");
    if status == EditStatus::Changed {
        assert_eq!(edited.cells, expected.cells, "{json}");
        assert_eq!((edited.undo.len(), edited.revision), (1, 8), "{json}");
    } else {
        assert_eq!(&edited, model, "{json}");
    }

    if !is_refused {
        let closed = [
            ProblemCode::Protected,
            ProblemCode::Locked,
            ProblemCode::LockChanged,
        ];
        for (codes, places) in [
            (&closed[..], &expected.skipped),
            (&[ProblemCode::Validation], &expected.invalid),
            (&[ProblemCode::ValidationAlert], &expected.warned),
        ] {
            assert_eq!(&places_with(codes, &result), places, "{json}");
        }

        let reported = result.problems.as_slice().iter();
        let unchanged: BTreeSet<u32> = reported
            .filter(|problem| problem.code == ProblemCode::NoChange)
            .filter_map(|problem| problem.edit_index)
            .collect();
        assert!(unchanged.is_superset(&expected.without_change), "{json}");
        assert!(unchanged.is_disjoint(&expected.with_change), "{json}");
    }

    // The check gave the same answer beforehand.
    assert_eq!(checked.status, result.status, "{json}");
    assert_eq!(checked.problems, result.problems, "{json}");
    assert_eq!(checked.effects, result.effects, "{json}");

    status
}

#[test]
fn random_lists_do_what_their_cells_do_one_by_one() {
    let mut random = Random(20_261_222);
    let mut seen = Vec::new();

    for _ in 0..10_000 {
        let model = random_model(&mut random);
        let edits: Vec<RandomEdit> = (0..=random.below(4))
            .map(|_| RandomEdit::new(&mut random))
            .collect();
        let list: Vec<&str> = edits.iter().map(|edit| edit.json.as_str()).collect();
        let json = format!("[{}]", list.join(","));
        let expected = expected(&model, &edits);

        for options in [EditOptions::default(), skipping()] {
            seen.push(assert_as_expected(&model, &json, &expected, &options));
        }
    }

    for status in [
        EditStatus::Changed,
        EditStatus::Unchanged,
        EditStatus::Refused,
    ] {
        let count = seen.iter().filter(|&&one| one == status).count();
        assert!(count > 100, "{status:?} came up {count} times");
    }
}
