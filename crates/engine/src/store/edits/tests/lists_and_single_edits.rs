//! A list of edits gives what the same edits give one by one, and a check of it says
//! so before and leaves nothing behind.

use sheetwrite_document::{
    apply_edits, check_edits, edits_from_json, EditOptions, EditResult, EditStatus, OnRefusedCell,
};

use super::{codes, open, paged_store, put, size, store};
use crate::store::edits::made_changes::tests::Random;
use crate::store::CellStore;

const LOCK_BY_ROW: Object = (
    "protectedRange",
    r#"{"id":"r1","areas":["A1:B6"],"lockedWhen":"=$H1=1"}"#,
);
const LOCK_OF_ONE_ROW: Object = (
    "protectedRange",
    r#"{"id":"r2","areas":["C3"],"lockedWhen":"=$G3=1"}"#,
);
const RULE_BY_ROW: Object = (
    "validationRule",
    r#"{"id":"v1","areas":["D1:D6"],"alert":{"style":"stop"},"condition":{"decimal":{"compare":{"less":"=$F1"}}}}"#,
);
const RULE_OF_ONE_ROW: Object = (
    "validationRule",
    r#"{"id":"v2","areas":["E3"],"alert":{"style":"stop"},"condition":{"decimal":{"compare":{"less":"=$G3"}}}}"#,
);

type Cells = Vec<(u8, u64, Option<String>)>;
type Object = (&'static str, &'static str);
type NewStore<'s> = &'s dyn Fn() -> CellStore;
type Fill<'s> = &'s dyn Fn(&mut CellStore);
/// The edits, and whether they are refused.
type Case<'s> = (NewStore<'s>, Vec<String>, bool);

const THREE_ONES: &str = r#"{"formula":"=SEQUENCE(3,1,1,0)"}"#;

fn write(cells: &str, value: &str) -> String {
    format!(r#"{{"action":"writeCells","target":"Data!{cells}","values":{value}}}"#)
}

fn clear(cells: &str) -> String {
    format!(r#"{{"action":"clearCells","target":"Data!{cells}"}}"#)
}

fn run(
    store: &mut CellStore,
    edits: &[String],
    on_refused_cell: OnRefusedCell,
) -> (EditResult, EditResult) {
    let json = format!("[{}]", edits.join(","));
    let options = EditOptions {
        on_refused_cell,
        ..EditOptions::default()
    };
    let before = shown(store);

    let list = || edits_from_json(&json).unwrap();
    let (checked, _) = open(store, |workbook| check_edits(list(), workbook, &options));
    assert_eq!(shown(store), before, "a check of {json}");

    let (applied, _) = open(store, |workbook| apply_edits(list(), workbook, &options));
    if applied.was_applied == Some(false) {
        assert_eq!(shown(store), before, "without {json}");
    }
    (checked, applied)
}

fn shown(store: &mut CellStore) -> Cells {
    store.commit_sources();
    let (columns, rows) = size();
    let cells = (0..rows).flat_map(|row| (0..columns).map(move |column| (row, column)));
    cells
        .map(|(row, column)| {
            let cell = store.get_cell(0, row, column);
            (cell.kind(), cell.num().to_bits(), cell.string())
        })
        .collect()
}

/// Whether the list was refused.
fn assert_like_single_edits(
    new_store: NewStore<'_>,
    edits: &[String],
    on_refused_cell: OnRefusedCell,
) -> bool {
    let mut at_once = new_store();
    let (checked, applied) = run(&mut at_once, edits, on_refused_cell);
    assert_eq!(checked.status, applied.status, "{edits:?}");
    assert_eq!(codes(&checked), codes(&applied), "{edits:?}");

    let mut one_by_one = new_store();
    let refused = edits.iter().find_map(|edit| {
        let (_, single) = run(&mut one_by_one, std::slice::from_ref(edit), on_refused_cell);
        (single.status == EditStatus::Refused).then(|| codes(&single))
    });

    let is_refused = applied.status == EditStatus::Refused;
    assert_eq!(
        is_refused,
        refused.is_some(),
        "{edits:?}: the list has {:?}, a single edit {refused:?}",
        codes(&applied)
    );
    if !is_refused {
        assert_eq!(shown(&mut at_once), shown(&mut one_by_one), "{edits:?}");
    }
    is_refused
}

#[test]
fn an_edit_sees_what_earlier_ones_let_the_workbook_calculate() {
    let with = |objects: &[Object], fill: Fill<'_>| {
        let mut new = store();
        put(&mut new, objects);
        fill(&mut new);
        new.commit_sources();
        new
    };
    let blocked = |new: &mut CellStore| {
        new.set_formula(0, 0, 6, "=SEQUENCE(3,1,1,0)", 0);
        new.set_number(0, 1, 6, 5.0, 0);
    };
    let spilled = |new: &mut CellStore| {
        new.set_formula(0, 0, 6, "=SEQUENCE(3)", 0);
    };
    let typed_under_a_spill = |new: &mut CellStore| {
        new.set_formula(0, 0, 6, "=SEQUENCE(3,1,F1,0)", 0);
        new.set_number(0, 1, 6, 5.0, 0);
        new.set_formula(0, 4, 7, "=G2", 0);
        new.set_formula(0, 5, 7, "=G2", 0);
    };
    let lock_by_nine = (
        "protectedRange",
        r#"{"id":"r3","areas":["A1:B6"],"lockedWhen":"=$H1=9"}"#,
    );

    let cases: [Case<'_>; 5] = [
        // A new spill reaches the cell that the lock reads.
        (
            &|| with(&[LOCK_OF_ONE_ROW], &|_| ()),
            vec![write("G1", THREE_ONES), write("C3", "7")],
            true,
        ),
        // A blocked spill reaches it once its way is free.
        (
            &|| with(&[LOCK_OF_ONE_ROW], &blocked),
            vec![clear("G2"), write("C3", "7")],
            true,
        ),
        // Without its formula, a spill's cells are free.
        (
            &|| with(&[], &spilled),
            vec![clear("G1"), clear("G2")],
            false,
        ),
        (
            &|| with(&[], &|_| ()),
            vec![write("G1", THREE_ONES), clear("G2")],
            true,
        ),
        // The typed 5 in G2 is covered for a while and comes back in a check.
        (
            &|| with(&[lock_by_nine], &typed_under_a_spill),
            vec![
                clear("G2"),
                write("A5", "7"),
                write("F1", "2"),
                write("A6", "7"),
            ],
            false,
        ),
    ];
    for (new_store, edits, is_refused) in cases {
        let found = assert_like_single_edits(new_store, &edits, OnRefusedCell::RejectBatch);
        assert_eq!(found, is_refused, "{edits:?}");
    }
}

fn fill_cell(store: &mut CellStore, (row, column, kind): (usize, usize, usize)) {
    if kind == 2 {
        store.set_number(0, row, column, 1.0, 0);
    } else {
        let formula = ["=SEQUENCE(3,1,1,0)", "=F1"][kind];
        store.set_formula(0, row, column, formula, 0);
    }
}

/// Dense sheets, and sheets with a data source that hold only a few unsaved cells.
#[test]
fn random_lists_give_what_their_edits_give_one_by_one() {
    let values = [
        "1",
        "0",
        "null",
        "5",
        THREE_ONES,
        r#"{"formula":"=SEQUENCE(1,3,1,0)"}"#,
        r#"{"formula":"=G1"}"#,
        r#"{"formula":"=SUM($F$1:$F$3)"}"#,
    ];
    let mut refused_count = 0;
    let list_count = 3_000;

    for seed in 0..list_count {
        let mut random = Random(seed);
        let mut objects = vec![LOCK_BY_ROW, LOCK_OF_ONE_ROW, RULE_BY_ROW, RULE_OF_ONE_ROW];
        objects.retain(|_| random.below(3) > 0);
        let filled: Vec<_> = (0..random.below(4))
            .map(|_| (random.below(4), 5 + random.below(3), random.below(3)))
            .collect();
        let fill = |new: &mut CellStore| {
            for cell in &filled {
                fill_cell(new, *cell);
            }
        };
        let unsaved_max = (random.below(3) == 0).then(|| 4 + random.below(8));
        let new_store = || {
            let mut new = unsaved_max.map_or_else(
                || {
                    let mut dense = store();
                    fill(&mut dense);
                    dense
                },
                |count_max| paged_store(count_max, fill),
            );
            put(&mut new, &objects);
            new.commit_sources();
            new
        };

        let edits: Vec<_> = (0..2 + random.below(3))
            .map(|_| {
                let column = ["A", "B", "C", "D", "E", "F", "G", "H"][random.below(8)];
                let first = 1 + random.below(4);
                let last = first + [0, 0, 0, 1, 2][random.below(5)];
                let cells = format!("{column}{first}:{column}{last}");
                if random.below(4) == 0 {
                    clear(&cells)
                } else {
                    write(&cells, values[random.below(8)])
                }
            })
            .collect();
        let on_refused_cell = [OnRefusedCell::RejectBatch, OnRefusedCell::Skip][random.below(2)];

        let is_refused = assert_like_single_edits(&new_store, &edits, on_refused_cell);
        refused_count += u32::from(is_refused);
    }

    assert!(
        (300..2_700).contains(&refused_count),
        "both answers occur: {refused_count}"
    );
}
