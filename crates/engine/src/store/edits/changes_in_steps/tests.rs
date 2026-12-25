use sheetwrite_document::{from_json, Change, DocumentChanges, SheetArea, SheetId, TabChange};

use crate::store::edits::changes_in_steps::WholeEdit;
use crate::store::edits::made_changes::tests::{
    area, block, cells, load_all, random_change, seen, store, Content, Random, ROWS,
};
use crate::store::edits::whole_store::whole_store;
use crate::store::CellStore;

const UNSAVED_MAX: usize = 1_000;

#[test]
fn an_edit_notes_only_the_spills_that_it_changes() {
    for spill_count in [100, 200, 400] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, spill_count * 2);
        store.set_sheet_name(sheet, "s1", "Data");
        store.begin_mutation();
        for spill in 0..spill_count {
            store.set_formula(sheet, spill * 2, 1, "=SEQUENCE(2,1)", 0);
        }
        store.set_formula(sheet, 0, 1, "=SEQUENCE(2,1)*A1", 0);
        store.commit_sources();
        let before = whole_store(&store);

        let mut steps = store.changes_in_steps(WholeEdit::MadeBefore);
        let number = block(1, 1, &[Content::Number(3.0)], None);
        // Nothing reads the first cell. The second is read by one spill.
        for (place, noted_count) in [((5, 3), 0), ((0, 0), 1)] {
            steps
                .make_confirmed(&[cells(place, number.clone())])
                .unwrap();
            let noted = steps.calculated_store().sheets[0].spill.noted_count();
            assert_eq!(noted, noted_count, "beside {spill_count} spills");
        }
        steps.take_back();
        assert_eq!(whole_store(&store), before);
    }
}

#[test]
fn a_refused_step_leaves_the_ones_before_it() {
    let mut store = store(None);
    let mut random = Random(3);
    let mut by_cell = self::store(None);
    let good = random_change(&mut random, &mut by_cell);
    let outside = Change::ClearCells(area((ROWS, 0), (ROWS, 0)));

    let mut alone = self::store(None);
    alone.make_confirmed(std::slice::from_ref(&good)).unwrap();

    let mut steps = store.changes_in_steps(WholeEdit::MadeBefore);
    steps.make_confirmed(&[good]).unwrap();
    assert!(steps.make_confirmed(&[outside]).is_err());
    steps.finish().unwrap();
    assert_eq!(seen(&store), seen(&alone));
}

/// Such an edit can come from somebody else, and no plan has checked it.
#[test]
fn a_dashboard_with_a_cell_is_refused_as_a_whole() {
    let mut store = store(None);
    let before = whole_store(&store);
    let tab = r#"{"sheetId":"board","name":"Board","visibility":"visible","kind":"dashboard"}"#;
    let dashboard = DocumentChanges {
        tabs: vec![TabChange::Add {
            place: 1,
            tab: from_json(tab).unwrap(),
        }],
        ..DocumentChanges::default()
    };
    let cell = Change::ClearCells(SheetArea {
        sheet_id: SheetId::new("board").unwrap(),
        ..area((0, 0), (0, 0))
    });

    let refused = store.make_confirmed(&[Change::Document(dashboard), cell]);
    assert!(refused.is_err());
    assert_eq!(whole_store(&store), before);
}

#[test]
fn the_limit_of_unsaved_cells_counts_for_the_whole_edit() {
    const LIMIT: usize = 3;
    let too_many = cells(
        (0, 0),
        block(LIMIT + 1, 1, &[Content::Number(1.0); LIMIT + 1], None),
    );
    let mut store = store(Some(LIMIT));
    load_all(&mut store);
    let before = whole_store(&store);

    let mut unlimited = self::store(Some(UNSAVED_MAX));
    let taking_away = unlimited
        .make_confirmed(std::slice::from_ref(&too_many))
        .unwrap()
        .undo;

    let mut steps = store.changes_in_steps(WholeEdit::MadeBefore);
    steps
        .make_confirmed(std::slice::from_ref(&too_many))
        .unwrap();
    assert!(steps.finish().is_err());
    assert_eq!(whole_store(&store), before);

    let mut store = self::store(Some(LIMIT));
    let mut steps = store.changes_in_steps(WholeEdit::MadeBefore);
    steps.make_confirmed(&[too_many]).unwrap();
    steps.make_confirmed(taking_away.changes()).unwrap();
    steps.finish().unwrap();
    assert_eq!(store.sheets[0].cells.unsaved_places().count(), 0);
}
