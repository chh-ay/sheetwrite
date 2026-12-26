use std::panic::{catch_unwind, AssertUnwindSafe};

use sheetwrite_base::{Area, Axis, Cut, LineMove, LineShift, Lines, PartShift, Shift};
use sheetwrite_document::{
    Change, ChangeRefusal, MoveChange, PassedEdit, RowOrder, RowSort, SheetArea, SheetId,
};

use super::exact_tests::full_workbook;
use super::tests::shift_on;
use crate::failing_step::with_failing_step;
use crate::sheet_handle::SheetHandle;
use crate::store::edits::changes_in_steps::WholeEdit;
use crate::store::edits::made_changes::tests::{at, block, cells, Content};
use crate::store::edits::whole_store::whole_store;
use crate::store::object_formulas::ObjectFormulas;
use crate::store::CellStore;

const DIFFERENCES_SHOWN: usize = 4;

struct Case {
    name: &'static str,
    /// Made before, and not a part of what is tried.
    earlier: Option<Change>,
    moved: Vec<Change>,
}

fn lines(axis: Axis, first: u32, count: u32) -> Lines {
    Lines::new(axis, first, count).unwrap()
}

fn sheet(id: &str) -> SheetId {
    SheetId::new(id).unwrap()
}

fn on_rest(shift: Shift) -> Change {
    Change::Move(MoveChange::Shift {
        sheet: sheet("s3"),
        shift,
    })
}

fn sort_on(id: &str, first: (usize, usize), last: (usize, usize)) -> Change {
    let cells = SheetArea {
        sheet_id: sheet(id),
        area: Area::new(at(first.0, first.1), at(last.0, last.1)),
    };
    let order = RowOrder::from_permutation(vec![2, 0, 1]).unwrap();
    Change::Move(MoveChange::Permute(RowSort::new(&cells, order).unwrap()))
}

/// Moves of every kind, on the sheets with a pivot's source, a name, tables, spills and notes.
fn cases() -> Vec<Case> {
    let row = |first, count| lines(Axis::Row, first, count);
    let column = |first, count| lines(Axis::Column, first, count);
    let part = |shift, across| on_rest(Shift::Part(PartShift::new(shift, across).unwrap()));
    let area = |first: (usize, usize), last: (usize, usize)| {
        Area::new(at(first.0, first.1), at(last.0, last.1))
    };
    let alone = |name, moved| Case {
        name,
        earlier: None,
        moved: vec![moved],
    };

    // The sorted columns stand apart after this, so the sort has two parts.
    let apart = shift_on(
        "s3",
        LineShift::Move(LineMove::new(column(1, 1), 2).unwrap()),
    );
    let store = full_workbook();
    let formulas = ObjectFormulas { tabs: &store.tabs };
    let sort = sort_on("s3", (8, 0), (10, 1));
    let in_two_parts = PassedEdit::new(&[sort], vec![apart.clone()], &formulas).unwrap();

    vec![
        alone("insert rows", shift_on("s1", LineShift::Insert(row(2, 2)))),
        alone("remove rows", shift_on("s1", LineShift::Remove(row(3, 3)))),
        Case {
            name: "insert columns on a full sheet",
            earlier: Some(cells(
                (1, 16_383),
                block(1, 1, &[Content::Number(5.0)], None),
            )),
            moved: vec![shift_on("s1", LineShift::Insert(column(2, 1)))],
        },
        alone(
            "remove columns",
            shift_on("s3", LineShift::Remove(column(3, 1))),
        ),
        alone(
            "move a row",
            shift_on("s1", LineShift::Move(LineMove::new(row(9, 1), 3).unwrap())),
        ),
        alone(
            "push cells",
            part(LineShift::Insert(row(2, 1)), column(7, 1)),
        ),
        alone(
            "pull cells",
            part(LineShift::Remove(row(7, 1)), column(3, 2)),
        ),
        alone(
            "cut",
            on_rest(Shift::Cut(
                Cut::new(area((8, 3), (8, 4)), at(0, 5)).unwrap(),
            )),
        ),
        alone(
            "cut past the end",
            on_rest(Shift::Cut(
                Cut::new(area((8, 3), (8, 4)), at(30, 20)).unwrap(),
            )),
        ),
        alone(
            "cut to another sheet",
            Change::Move(MoveChange::CutToSheet {
                source: sheet("s3"),
                target: sheet("s1"),
                cut: Cut::new(area((0, 0), (1, 0)), at(7, 1)).unwrap(),
            }),
        ),
        alone("sort", sort_on("s1", (7, 0), (9, 1))),
        Case {
            name: "sort in two parts",
            earlier: Some(apart),
            moved: in_two_parts.left,
        },
    ]
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Own,
    Peers,
}

fn workbook(is_in_pages: bool, earlier: Option<&Change>) -> CellStore {
    let mut store = full_workbook();
    if is_in_pages {
        for sheet in 0..3 {
            store.convert_sheet_to_local_paged(SheetHandle::from_raw(sheet));
        }
    }
    if let Some(change) = earlier {
        store.make_confirmed(std::slice::from_ref(change)).unwrap();
    }
    store
}

/// Typed before the move, the move, and typed behind it, also past the end of the sheet.
fn edit_with(moved: &[Change]) -> Vec<Change> {
    let typed = |place, number| cells(place, block(1, 1, &[Content::Number(number)], None));
    let mut edit = vec![typed((2, 2), 1_000.0)];
    edit.extend(moved.iter().cloned());
    edit.push(typed((40, 12), 7.0));
    edit
}

#[test]
fn a_move_that_fails_at_any_step_leaves_the_whole_workbook_as_it_was() {
    let mut faults = Vec::new();
    let mut refused_count = 0;

    for case in cases() {
        let edit = edit_with(&case.moved);
        for (is_in_pages, kind) in [
            (false, Kind::Own),
            (false, Kind::Peers),
            (true, Kind::Own),
            (true, Kind::Peers),
        ] {
            let before = whole_store(&workbook(is_in_pages, case.earlier.as_ref()));
            for failing_step in 0.. {
                let mut store = workbook(is_in_pages, case.earlier.as_ref());
                let mut failed_at = None;
                let made = catch_unwind(AssertUnwindSafe(|| {
                    let mut steps = store.changes_in_steps(WholeEdit::MadeBefore);
                    let (made, step) = with_failing_step(failing_step, || match kind {
                        Kind::Own => steps.make_own(&edit),
                        Kind::Peers => steps.make_confirmed(&edit),
                    });
                    failed_at = step;
                    steps.take_back();
                    made
                }));

                let name = format!(
                    "{}, pages {is_in_pages}, {kind:?}, {failing_step}",
                    case.name
                );
                let Some(step) = failed_at else {
                    assert!(matches!(made, Ok(Ok(()))), "{name}: {made:?}");
                    if whole_store(&store) != before {
                        faults.push(format!("{name}: taken back, and not as before"));
                    }
                    break;
                };
                refused_count += 1;
                let reason = match made {
                    Err(_) => "PANICKED".to_owned(),
                    Ok(Ok(())) => "ANSWERED SUCCESS".to_owned(),
                    Ok(Err(ChangeRefusal::Fault(subject))) => format!("FAULT {subject}"),
                    Ok(Err(_)) => {
                        let after = whole_store(&store);
                        if after == before {
                            continue;
                        }
                        let pairs = before.iter().zip(&after);
                        let changed: Vec<_> = pairs
                            .filter(|(old, new)| old != new)
                            .take(DIFFERENCES_SHOWN)
                            .collect();
                        format!("{} lines, not {}: {changed:#?}", after.len(), before.len())
                    }
                };
                faults.push(format!("{name} ({step}): {reason}"));
            }
        }
    }

    println!("{refused_count} failing steps tried");
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
