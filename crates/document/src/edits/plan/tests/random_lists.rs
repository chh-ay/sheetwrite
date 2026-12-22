//! Random lists of edits against the same edits made one cell at a time.

use std::collections::BTreeSet;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, CellPos};

use super::super::cells_of;
use super::model::{
    area, clear, place, skipping, write, Cells, Model, Place, COLUMN_COUNT, ROW_COUNT, TOTALS,
};
use crate::address::A1Reference;
use crate::document::tests::Random;
use crate::edits::apply::{check_edits, EditOptions, OnRefusedCell};
use crate::edits::edit::edits_from_json;
use crate::edits::result::{EditResult, EditStatus};
use crate::ids::SheetId;
use crate::problem::ProblemCode;

/// What a list of edits does, worked out one cell at a time.
#[derive(Default)]
struct Expected {
    cells: Cells,
    /// Cells of protected ranges that an edit names.
    skipped: BTreeSet<Place>,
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

fn expected(model: &Model, edits: &[RandomEdit]) -> Expected {
    let mut expected = Expected {
        cells: model.cells.clone(),
        ..Expected::default()
    };
    let mut named = BTreeSet::new();

    for (index, edit) in (0..).zip(edits) {
        let sheet_id = SheetId::new(edit.sheet_id).unwrap();
        let mut holds_all = true;
        let mut is_first_on_cells = true;
        let mut array_cells = 0;

        for at in edit.cells() {
            let place = place(&sheet_id, at);
            is_first_on_cells &= named.insert(place.clone());

            if edit.sheet_id == "s1" && model.is_closed(at) {
                expected.skipped.insert(place);
                holds_all = false;
                continue;
            }

            array_cells += usize::from(model.array.is_some_and(|array| array.contains(at)));
            let is_in_pivot = model.pivot.is_some_and(|pivot| pivot.contains(at));
            let Ok(content) = edit.content_at(at) else {
                expected.has_fault = true;
                continue;
            };
            expected.has_fault |= edit.sheet_id == "s1" && is_in_pivot;

            let is_there = expected.cells.get(&place) == content.as_ref();
            holds_all &= is_there;
            expected.has_change |= !is_there;
            match content {
                Some(held) => expected.cells.insert(place, held),
                None => expected.cells.remove(&place),
            };
        }

        // All cells of the array change, or none.
        let is_cut = array_cells > 0
            && model
                .array
                .is_some_and(|all| array_cells < cells_of(all).count());
        expected.has_fault |= edit.sheet_id == "s1" && is_cut;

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
        let other = r#"{"id":"r2","areas":["C1:C3","E5:F8"]}"#;
        model = model.protect(TOTALS).protect(other);
    }
    // One inside a protected range, and one partly outside.
    model.pivot = match random.below(8) {
        0 => Some(area((4, 4), (5, 5))),
        1 => Some(area((1, 1), (1, 3))),
        _ => None,
    };
    model.array = match random.below(4) {
        0 => Some(area((0, 0), (1, 0))),
        1 => Some(area((3, 1), (4, 2))),
        2 => Some(area((5, 3), (5, 3))),
        _ => None,
    };

    model
}

/// The cells that the result names as protected.
fn skipped_places(result: &EditResult) -> BTreeSet<Place> {
    let sheet_id = SheetId::new("s1").unwrap();
    let skipped = result.problems.as_slice().iter();

    skipped
        .filter(|problem| problem.code == ProblemCode::Protected)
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
    let is_refused = expected.has_fault || !is_skipping && !expected.skipped.is_empty();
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
        assert_eq!(skipped_places(&result), expected.skipped, "{json}");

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
