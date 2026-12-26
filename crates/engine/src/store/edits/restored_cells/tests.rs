use sheetwrite_base::Axis;
use sheetwrite_document::{CellChange, Change, ChangeRefusal, KeptLines, SheetId, Undo};

use crate::convert::usize_from_u32;
use crate::store::edits::tests::apply;
use crate::store::edits::whole_store::whole_store;
use crate::store::pivot_tests::{fixture, make_fixture_pivot};
use crate::store::CellStore;

const ROW_COUNT: usize = 12;
const COLUMN_COUNT: usize = 5;

/// What the version has.
const BEFORE: [&str; 4] = [
    r#"[{"action":"writeCells","target":"Data!A1","values":[["Item",3,true],["pen",5,null]]}]"#,
    r#"[{"action":"writeCells","target":"Data!D1","values":[[{"formula":"=B1*2"}],[{"formula":"=SUM(B1:B2)"}]]}]"#,
    r#"[{"action":"writeCells","target":"Data!A12","values":[["last"]]}]"#,
    r#"[{"action":"setCellStyle","target":"Data!B1:B3","style":{"font":{"bold":true}}}]"#,
];

fn workbook(edits: &[&str]) -> CellStore {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(COLUMN_COUNT, ROW_COUNT);
    store.set_sheet_name(sheet, "s1", "Data");
    for edit in edits {
        let (result, made) = apply(&mut store, edit);
        assert!(made.is_some(), "{edit}: {:?}", result.problems);
    }
    store
}

fn difference(now: &mut CellStore, version: &CellStore) -> Result<Vec<Change>, ChangeRefusal> {
    now.cells_as_in(version, &SheetId::new("s1").unwrap())
}

/// All but the counters of edits, which only go up.
fn whole(store: &CellStore) -> Vec<String> {
    let lines = whole_store(store).into_iter();
    lines.filter(|line| !line.starts_with("edit ")).collect()
}

/// What a cell shows and how it looks.
fn cells(store: &CellStore) -> Vec<String> {
    let places = (0..ROW_COUNT).flat_map(|row| (0..COLUMN_COUNT).map(move |column| (row, column)));
    places
        .map(|(row, column)| {
            let cell = store.get_cell(0, row, column);
            let data = &store.sheets[crate::sheet_handle::SheetHandle::from_raw(0)].cells;
            let style = data.style_at(data.index(row, column));
            let look = style
                .checked_sub(2)
                .and_then(|place| store.styles.formats().nth(usize_from_u32(place)));
            format!(
                "{row},{column}: {:?} {} {look:?}",
                cell.string(),
                cell.num()
            )
        })
        .collect()
}

#[test]
fn the_changes_bring_back_every_cell_and_an_undo_takes_them_back() {
    let version = workbook(&BEFORE);
    for later in [
        r#"[{"action":"writeCells","target":"Data!B1","values":[[99]]}]"#,
        r#"[{"action":"writeCells","target":"Data!D2","values":[["text for a formula"]]}]"#,
        r#"[{"action":"writeCells","target":"Data!C3:E3","values":[[{"formula":"=D1"},7,"new"]]}]"#,
        r#"[{"action":"clearCells","target":"Data!A1:E12"}]"#,
        r#"[{"action":"clearCells","target":"Data!A1:E12","parts":["styles"]}]"#,
        r#"[{"action":"setCellStyle","target":"Data!A1:C5","style":{"font":{"italic":true}}}]"#,
        r#"[{"action":"insertCells","target":"Data!B1:B2","shift":"down"}]"#,
        r#"[{"action":"deleteCells","target":"Data!A1:B1","shift":"up"}]"#,
    ] {
        let mut now = workbook(&BEFORE);
        let (result, made) = apply(&mut now, later);
        assert!(made.is_some(), "{later}: {:?}", result.problems);
        let before_restore = whole(&now);

        let changes = difference(&mut now, &version).unwrap();
        assert!(!changes.is_empty(), "{later}");
        let undo = now.make_confirmed(&changes).unwrap().undo;

        assert_eq!(cells(&now), cells(&version), "{later}");
        assert!(
            difference(&mut now, &version).unwrap().is_empty(),
            "{later}"
        );
        now.make_undo(&undo).unwrap();
        assert_eq!(whole(&now), before_restore, "{later}");
    }
}

/// So that a lock on a cell that stays the same can't stop the step.
#[test]
fn only_the_cells_that_differ_are_written() {
    let version = workbook(&BEFORE);
    let mut now = workbook(&BEFORE);
    apply(
        &mut now,
        r#"[{"action":"writeCells","target":"Data!B2","values":[[6]]}]"#,
    );

    let changes = difference(&mut now, &version).unwrap();

    let [Change::Cells(CellChange::ScatteredCells { cells, .. })] = changes.as_slice() else {
        panic!("one change of content, not {changes:?}");
    };
    let places: Vec<_> = cells
        .places()
        .iter()
        .map(|at| (at.row.index(), at.col.index()))
        .collect();
    assert_eq!(places, [(1, 1)]);
}

/// Others keep their undo steps for the cells between, and a lock there stops nothing.
#[test]
fn of_two_restyled_corners_only_the_corners_get_a_style() {
    let version = workbook(&BEFORE);
    let mut now = workbook(&BEFORE);
    for corner in ["A1", "E12"] {
        let edit = format!(
            r#"[{{"action":"setCellStyle","target":"Data!{corner}","style":{{"font":{{"italic":true}}}}}}]"#
        );
        apply(&mut now, &edit);
    }

    let changes = difference(&mut now, &version).unwrap();

    let [Change::Cells(CellChange::Styles { styles, .. })] = changes.as_slice() else {
        panic!("one change of styles, not {changes:?}");
    };
    let of_each_cell = styles.styles().enumerate();
    let restyled: Vec<_> = of_each_cell
        .filter_map(|(index, style)| style.map(|_| index))
        .collect();
    assert_eq!(restyled, [0, ROW_COUNT * COLUMN_COUNT - 1]);
    now.make_confirmed(&changes).unwrap();
    assert_eq!(cells(&now), cells(&version));
}

const fn kept(first: u32, count: u32, earlier_first: u32) -> KeptLines {
    KeptLines {
        first,
        count,
        earlier_first: Some(earlier_first),
    }
}

/// A hint only saves work: the result is the version with any of them.
#[test]
fn inserted_and_deleted_lines_go_back_with_any_hint() {
    let version = workbook(&BEFORE);
    let sheet_id = SheetId::new("s1").unwrap();
    for (later, axis, true_hint, cell_changes) in [
        (
            r#"{"action":"insertCells","target":"Data!1:2"}"#,
            Axis::Row,
            vec![kept(2, 12, 0)],
            0,
        ),
        (
            r#"{"action":"deleteCells","target":"Data!3:11"}"#,
            Axis::Row,
            vec![kept(0, 2, 0), kept(2, 1, 11)],
            1,
        ),
        (
            r#"{"action":"deleteCells","target":"Data!1:2"}"#,
            Axis::Row,
            vec![kept(0, 10, 2)],
            2,
        ),
        (
            r#"{"action":"insertCells","target":"Data!B:B"}"#,
            Axis::Column,
            vec![kept(0, 1, 0), kept(2, 4, 1)],
            0,
        ),
    ] {
        let wrong = vec![kept(0, 3, 1), kept(1, 9, 0), kept(7, 50, 7)];
        for (hint, is_true) in [(true_hint, true), (Vec::new(), false), (wrong, false)] {
            let mut now = workbook(&BEFORE);
            let (result, made) = apply(&mut now, &format!("[{later}]"));
            assert!(made.is_some(), "{later}: {:?}", result.problems);
            let before_restore = whole(&now);

            let mut undos: Vec<Undo> = Vec::new();
            for axis_now in [Axis::Row, Axis::Column] {
                let of_this_axis = hint.iter().copied().filter(|_| axis_now == axis);
                let own_hint = of_this_axis.collect::<Vec<_>>();
                let lines = now.lines_as_in(&version, &sheet_id, axis_now, &own_hint);
                undos.push(now.make_confirmed(&lines.unwrap()).unwrap().undo);
            }
            let changes = difference(&mut now, &version).unwrap();
            if is_true {
                assert_eq!(changes.len(), cell_changes, "{later}: {changes:?}");
            }
            undos.push(now.make_confirmed(&changes).unwrap().undo);

            assert_eq!(cells(&now), cells(&version), "{later} {hint:?}");
            assert!(
                difference(&mut now, &version).unwrap().is_empty(),
                "{later} {hint:?}"
            );
            for undo in undos.iter().rev() {
                now.make_undo(undo).unwrap();
            }
            assert_eq!(whole(&now), before_restore, "{later} {hint:?}");
        }
    }
}

/// Their contents, by the changes that write them.
fn written_places(changes: &[Change]) -> Vec<(u32, u32)> {
    let written = changes.iter().flat_map(|change| {
        let Change::Cells(CellChange::ScatteredCells { cells, .. }) = change else {
            panic!("only content differs, not {change:?}");
        };
        cells.places().to_vec()
    });
    written.map(|at| (at.row.index(), at.col.index())).collect()
}

/// The pivot itself goes back as an object, and its cells follow from it.
#[test]
fn cells_that_a_pivot_fills_are_never_written() {
    let report = SheetId::new("s2").unwrap();
    let workbook = |typed: Option<f64>, has_pivot: bool| {
        let (mut store, source, output) = fixture(12);
        store.set_sheet_name(source, "s1", "Data");
        store.set_sheet_name(output, "s2", "Report");
        if let Some(number) = typed {
            store.set_number(output, 1, 1, number, 0);
        }
        if has_pivot {
            make_fixture_pivot(&mut store, source, output);
        }
        store.commit_sources();
        store
    };

    for (typed_then, pivot_then, typed_now, pivot_now, expected) in [
        (None, false, None, true, &[][..]),
        (None, true, None, false, &[]),
        // The typed number blocks the pivot, and is somebody's own.
        (Some(5.0), true, None, true, &[(1, 1)]),
        (None, true, Some(5.0), true, &[(1, 1)]),
    ] {
        let version = workbook(typed_then, pivot_then);
        let mut now = workbook(typed_now, pivot_now);

        let changes = now.cells_as_in(&version, &report).unwrap();

        let name = format!("{typed_then:?} {pivot_then} to {typed_now:?} {pivot_now}");
        assert_eq!(written_places(&changes), expected, "{name}");
    }
}

/// How many rows are stored is the engine's own affair: a sheet has them all.
#[test]
fn sheets_that_store_different_sizes_are_the_same_sheet() {
    let far = r#"[{"action":"writeCells","target":"Data!G40","values":[["far away"]]}]"#;
    let near = workbook(&BEFORE);
    let mut emptied = workbook(&BEFORE);
    apply(&mut emptied, far);
    apply(
        &mut emptied,
        r#"[{"action":"clearCells","target":"Data!G40"}]"#,
    );
    let mut now = workbook(&BEFORE);

    assert_eq!(difference(&mut now, &emptied).unwrap().len(), 0);
    assert_eq!(difference(&mut emptied, &near).unwrap().len(), 0);

    let version = workbook(&[BEFORE[0], far]);
    let mut now = workbook(&[BEFORE[0]]);
    let there = difference(&mut now, &version).unwrap();
    assert_eq!(written_places(&there), [(39, 6)]);
    let undo = now.make_confirmed(&there).unwrap().undo;
    assert_eq!(now.get_cell(0, 39, 6).string().as_deref(), Some("far away"));
    let back = difference(&mut now, &near).unwrap();
    let contents: Vec<_> = back
        .into_iter()
        .filter(|change| matches!(change, Change::Cells(CellChange::ScatteredCells { .. })))
        .collect();
    assert!(written_places(&contents).contains(&(39, 6)));
    now.make_undo(&undo).unwrap();
    assert_eq!(now.get_cell(0, 39, 6).string(), None);
}

#[test]
fn of_a_spill_only_its_formula_is_written() {
    let spill =
        r#"[{"action":"writeCells","target":"Data!A5","values":[[{"formula":"=SEQUENCE(4)"}]]}]"#;
    let mut without = workbook(&[]);
    let mut with = workbook(&[spill]);
    assert_eq!(with.get_cell(0, 7, 0).num(), 4.0);

    let made = difference(&mut without, &with).unwrap();
    let removed = difference(&mut with, &without).unwrap();

    assert_eq!(written_places(&made), [(4, 0)]);
    assert_eq!(written_places(&removed), [(4, 0)]);
}

/// The same look can have another number in each workbook.
#[test]
fn styles_are_compared_by_what_they_say() {
    let bold = r#"[{"action":"setCellStyle","target":"Data!A1","style":{"font":{"bold":true}}}]"#;
    let italic =
        r#"[{"action":"setCellStyle","target":"Data!B1","style":{"font":{"italic":true}}}]"#;
    let version = workbook(&[bold, italic]);
    let mut now = workbook(&[italic, bold]);

    assert!(difference(&mut now, &version).unwrap().is_empty());
}

/// One stores a long column and the other a long row. Between them is nothing to compare.
#[test]
fn only_cells_that_one_of_the_two_stores_are_compared() {
    let of_size = |column_count: usize, row_count: usize| {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(column_count, row_count);
        store.set_sheet_name(sheet, "s1", "Data");
        store
    };
    let sheet_id = SheetId::new("s1").unwrap();
    let (long, wide) = (of_size(1, 100_000), of_size(2_000, 3));

    for (now, version) in [(&long, &wide), (&wide, &long)] {
        let pieces = now.pieces_of(version, &sheet_id).unwrap();
        let cell_count: u64 = pieces
            .iter()
            .map(|area| {
                let (first, last) = (area.first(), area.last());
                let rows = u64::from(last.row.index() - first.row.index() + 1);
                rows * u64::from(last.col.index() - first.col.index() + 1)
            })
            .sum();
        assert_eq!(cell_count, 100_000 + 3 * 1_999);
    }
}
