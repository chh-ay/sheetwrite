//! Two spills that want one cell: who holds it, and that everyone sees the same.

use super::*;
use crate::convert::{f64_from_usize, u32_from_usize, usize_from_u32};

type Cell = (usize, usize);

const ROWS: usize = 10;
const COLUMNS: usize = 7;
/// The two numbers that the spills of the random test read as their size.
const INPUTS: [Cell; 2] = [(0, 6), (1, 6)];

/// The source of every cell, by row and column; empty for a blank one.
type Sources = Vec<String>;

fn write(store: &mut CellStore, sheet: u32, (row, column): Cell, source: &str) {
    if source.starts_with('=') {
        store.set_formula(sheet, row, column, source, 0);
    } else if let Ok(number) = source.parse() {
        store.set_number(sheet, row, column, number, 0);
    } else {
        store.clear_cell(sheet, row, column, 0);
    }
}

/// Sets or removes marks, as the operation that an edit brings does.
fn mark(store: &mut CellStore, changes: &[SpillHolderChange]) {
    for change in changes {
        let (SpillHolderChange::Mark(key) | SpillHolderChange::RemoveMark(key)) = change;
        let id = format!("{}-{}", key.row, key.column);
        let action = match change {
            SpillHolderChange::Mark(_) => {
                let cell = a1(key.row, key.column);
                format!(r#""put":{{"id":"{id}","cell":"{cell}"}}"#)
            }
            SpillHolderChange::RemoveMark(_) => format!(r#""remove":"{id}""#),
        };
        let answer = store.change_objects(&format!(
            r#"[{{"type":"spillHolder","sheetId":"s0",{action}}}]"#
        ));
        assert!(!answer.contains("refused"), "{answer}");
    }
}

fn a1(row: u32, column: u32) -> String {
    let letter = char::from(b'A' + u8::try_from(column).expect("a narrow sheet"));
    format!("{letter}{}", row + 1)
}

/// The marked cells as row and column, in order.
fn marks(store: &CellStore) -> Vec<Cell> {
    let (marked, mut keys) = store.spill_holders();
    keys.extend(
        marked
            .ids()
            .filter_map(|id| store.formula_slots.location(id)),
    );
    let mut cells: Vec<Cell> = keys
        .into_iter()
        .map(|key| (usize_from_u32(key.row), usize_from_u32(key.column)))
        .collect();
    cells.sort_unstable();
    cells
}

/// One edit made here, in its own calculation. Returns the marks it changes.
fn edit(store: &mut CellStore, cell: Cell, source: &str) -> Vec<SpillHolderChange> {
    store.begin_mutation();
    write(store, 0, cell, source);
    store.commit_own_edit();
    let before = shown(store);
    let changes = store.take_spill_holder_changes();
    mark(store, &changes);

    // Marks say what the sheet shows already, so they change nothing here.
    store.recompute_changed();
    assert_eq!(shown(store), before);
    changes
}

/// The same edit as a peer gets it, together with the marks it changed.
fn follow(store: &mut CellStore, cell: Cell, source: &str, changes: &[SpillHolderChange]) {
    store.begin_mutation();
    write(store, 0, cell, source);
    mark(store, changes);
    store.commit_sources();
}

/// A new workbook with these sources and marks.
fn opened(sources: &Sources, marks: &[Cell]) -> CellStore {
    let mut store = empty_sheet();
    store.begin_mutation();
    for (index, source) in sources.iter().enumerate() {
        write(&mut store, 0, cell_at(index), source);
    }
    for &(row, column) in marks {
        mark(&mut store, &[SpillHolderChange::Mark(key(row, column))]);
    }
    store.commit_sources();
    store
}

fn key(row: usize, column: usize) -> AbsCellKey {
    let sheet = SheetHandle::from_raw(0);
    AbsCellKey::new(sheet, u32_from_usize(row), u32_from_usize(column))
}

const fn cell_at(index: usize) -> Cell {
    (index.div_euclid(COLUMNS), index % COLUMNS)
}

/// What each cell shows, one row per line.
fn shown(store: &CellStore) -> String {
    let cell = |row, column| {
        let cell = store.get_cell(0, row, column);
        match cell.string() {
            Some(text) => text,
            None if cell.kind() == KIND_EMPTY => ".".to_owned(),
            None => cell.num().to_string(),
        }
    };
    let row = |row| {
        let cells: Vec<_> = (0..COLUMNS).map(|column| cell(row, column)).collect();
        cells.join(" ")
    };
    (0..ROWS).map(row).collect::<Vec<_>>().join("\n")
}

fn empty_sheet() -> CellStore {
    let mut store = CellStore::new();
    assert_eq!(store.add_sheet(COLUMNS, ROWS), 0);
    assert!(store.set_sheet_name(0, "s0", "Sheet1"));
    store
}

const A2: Cell = (1, 0);
const B1: Cell = (0, 1);
const B2: Cell = (1, 1);
const E1: Cell = (0, 4);
const ACROSS: &str = "=SEQUENCE(1,3)";
const DOWN: &str = "=SEQUENCE(3)";

fn is_blocked(store: &CellStore, (row, column): Cell) -> bool {
    string(store, 0, row, column).as_deref() == Some("#SPILL!")
}

/// Recorded from Excel 16.0.20625: the first one entered keeps the cells.
#[test]
fn the_spill_that_holds_the_cells_keeps_them() {
    for [(first, first_source), (second, second_source)] in
        [[(A2, ACROSS), (B1, DOWN)], [(B1, DOWN), (A2, ACROSS)]]
    {
        let mut store = empty_sheet();
        edit(&mut store, first, first_source);
        edit(&mut store, second, second_source);
        assert!(!is_blocked(&store, first));
        assert!(is_blocked(&store, second));

        // B1 comes first anyway; only A2 needs a mark to keep the cells.
        assert_eq!(marks(&store), if first == A2 { vec![A2] } else { vec![] });

        // The holder deleted and entered again finds the cells taken.
        edit(&mut store, first, "");
        assert!(!is_blocked(&store, second));
        edit(&mut store, first, first_source);
        assert!(is_blocked(&store, first));
        assert!(!is_blocked(&store, second));
    }
}

/// Recorded from Excel 16.0.20625: the cells a holder gives up stay with the
/// other spill when the first one grows again.
#[test]
fn a_holder_that_shrinks_loses_the_cells_for_good() {
    let mut store = empty_sheet();
    edit(&mut store, E1, "3");
    edit(&mut store, A2, "=SEQUENCE(1,E1)");
    edit(&mut store, B1, DOWN);
    assert!(is_blocked(&store, B1));

    edit(&mut store, E1, "1");
    assert!(!is_blocked(&store, B1));
    assert!(marks(&store).is_empty());

    edit(&mut store, E1, "3");
    assert!(is_blocked(&store, A2));
    assert!(!is_blocked(&store, B1));
}

/// Two people enter overlapping spills before either sees the other's.
#[test]
fn two_people_see_the_same_holder_whichever_edit_arrives_first() {
    let mut views = Vec::new();
    for [(own, own_source), (other, other_source)] in
        [[(A2, ACROSS), (B1, DOWN)], [(B1, DOWN), (A2, ACROSS)]]
    {
        let mut store = empty_sheet();
        edit(&mut store, own, own_source);
        store.begin_mutation();
        write(&mut store, 0, other, other_source);
        store.commit_sources();
        views.push((shown(&store), marks(&store)));
    }
    assert_eq!(views[0], views[1]);
    assert!(views[0].1.is_empty());
}

/// Setting the mark, as undo does, moves the cells; removing it moves them back.
#[test]
fn a_mark_moves_the_cells_to_its_spill() {
    let mut sources = vec![String::new(); ROWS * COLUMNS];
    sources[COLUMNS] = ACROSS.to_owned();
    sources[1] = DOWN.to_owned();
    let mut store = opened(&sources, &[]);
    assert!(is_blocked(&store, A2));

    let mark_of_a2 = key(1, 0);
    for (change, blocked, holder) in [
        (SpillHolderChange::Mark(mark_of_a2), B1, A2),
        (SpillHolderChange::RemoveMark(mark_of_a2), A2, B1),
    ] {
        store.begin_mutation();
        mark(&mut store, &[change]);
        store.commit_sources();
        assert!(is_blocked(&store, blocked));
        assert!(!is_blocked(&store, holder));
    }
}

/// B1 wants A2's cells only while A2 spills over C2, so neither can win. That ends
/// the calculation all the same, with the same result for everyone.
#[test]
fn a_spill_that_depends_on_the_one_it_evicts_ends_the_same_for_everyone() {
    let mut sources = vec![String::new(); ROWS * COLUMNS];
    sources[COLUMNS] = ACROSS.to_owned();
    sources[1] = "=SEQUENCE(IF(C2=3,3,1))".to_owned();
    let together = shown(&opened(&sources, &[]));

    for order in [[A2, B1], [B1, A2]] {
        let mut store = empty_sheet();
        for (row, column) in order {
            store.begin_mutation();
            write(
                &mut store,
                0,
                (row, column),
                &sources[row * COLUMNS + column],
            );
            store.commit_sources();
        }
        assert_eq!(shown(&store), together, "entered as {order:?}");
    }
}

/// A mark follows its formula, and the blocked spill keeps finding it there.
#[test]
fn inserted_rows_take_the_mark_along() {
    let mut store = empty_sheet();
    edit(&mut store, A2, ACROSS);
    edit(&mut store, B1, DOWN);
    store.begin_mutation();
    store.add_rows(0, 0, 1);
    store.commit_own_edit();
    assert!(store.take_spill_holder_changes().is_empty());
    assert_eq!(marks(&store), [(2, 0)]);
    assert!(is_blocked(&store, B2));
    assert!(!is_blocked(&store, (2, 0)));
}

/// The edit calculates the loop of F1 and G1 anew, and with it both spills.
#[test]
fn a_spill_beside_a_loop_keeps_the_cells_it_holds() {
    let mut store = empty_sheet();
    edit(&mut store, (4, 4), "1");
    edit(&mut store, (0, 5), "=SEQUENCE(2,1,G2+E5*0,0)");
    edit(&mut store, (0, 6), "=SEQUENCE(2,1,F2,0)");
    edit(&mut store, A2, "=SEQUENCE(1,3,COLUMNS(F1:F2))");
    edit(&mut store, B1, "=SEQUENCE(E5,1,COLUMNS(G1:G2))");
    assert!(!is_blocked(&store, A2) && !is_blocked(&store, B1));

    edit(&mut store, (4, 4), "3");
    assert!(!is_blocked(&store, A2) && is_blocked(&store, B1));
}

struct Random(u32);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        usize_from_u32(self.0 >> 8) % limit
    }

    fn source(&mut self) -> &'static str {
        const SOURCES: [&str; 9] = [
            "",
            "",
            "7",
            "=SEQUENCE(G1)",
            "=SEQUENCE(1,G1)",
            "=SEQUENCE(G2,G1)",
            "=SEQUENCE(2,G2)",
            "=SEQUENCE(G2)",
            "=SUM(A1:C3)",
        ];
        SOURCES[self.below(SOURCES.len())]
    }
}

/// After each own edit, a workbook opened from the sources and marks, and a peer
/// that followed every edit, show what the editor sees.
#[test]
fn everyone_sees_the_spills_the_editor_sees() {
    let mut random = Random(11);
    let mut kept_by_mark = 0;
    for _ in 0..60 {
        let mut editor = empty_sheet();
        let mut peer = empty_sheet();
        let mut sources = vec![String::new(); ROWS * COLUMNS];
        for _ in 0..40 {
            let (cell, source) = if random.below(4) == 0 {
                let size = f64_from_usize(1 + random.below(4));
                (INPUTS[random.below(2)], size.to_string())
            } else {
                let cell = (random.below(ROWS), random.below(COLUMNS - 1));
                (cell, random.source().to_owned())
            };
            let changes = edit(&mut editor, cell, &source);
            follow(&mut peer, cell, &source, &changes);
            sources[cell.0 * COLUMNS + cell.1] = source;
            let marks = marks(&editor);
            kept_by_mark += marks.len();

            let expected = shown(&editor);
            let input = || format!("{cell:?}, marks {marks:?}, sources {sources:?}");
            assert_eq!(shown(&peer), expected, "peer: {}", input());
            assert_eq!(
                shown(&opened(&sources, &marks)),
                expected,
                "opened: {}",
                input()
            );
        }
    }
    assert!(kept_by_mark > 200, "only {kept_by_mark} marks");
}

#[test]
fn spills_apart_from_each_other_get_no_mark() {
    let mut store = empty_sheet();
    edit(&mut store, (0, 0), DOWN);
    edit(&mut store, (0, 2), DOWN);
    assert!(marks(&store).is_empty());
    assert_eq!(store.spill_anchor_row(0, 2, 2), 0);
}
