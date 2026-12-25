use sheetwrite_document::Undo;

use crate::sheet_handle::SheetHandle;
use crate::store::edits::made_changes::tests::{
    index, load_all, seen, store, Random, COLUMNS, ROWS,
};
use crate::store::CellStore;
use crate::types::{KIND_BOOL, KIND_EMPTY, KIND_NUMBER, KIND_STRING};

/// One of the writes that the host makes for an edit, the same for each store.
#[derive(Clone, Debug)]
enum Write {
    Block {
        first: (usize, usize),
        size: (usize, usize),
        cells: Cells,
    },
    Sparse {
        offsets: Vec<u32>,
        cells: Cells,
    },
    Clear {
        first: (usize, usize),
        last: (usize, usize),
        contents: bool,
        style: bool,
    },
    Restyle {
        first: (usize, usize),
        last: (usize, usize),
    },
}

#[derive(Clone, Debug)]
struct Cells {
    kinds: Vec<u8>,
    numbers: Vec<f64>,
    texts: Vec<u8>,
    text_ends: Vec<u32>,
    styles: Vec<u32>,
    formula_offsets: Vec<u32>,
    formulas: Vec<String>,
}

fn random_cells(random: &mut Random, offsets: &[u32]) -> Cells {
    let mut cells = Cells {
        kinds: Vec::new(),
        numbers: Vec::new(),
        texts: Vec::new(),
        text_ends: vec![0],
        styles: Vec::new(),
        formula_offsets: Vec::new(),
        formulas: Vec::new(),
    };
    let may_have_formulas = random.below(2) == 0;

    for &offset in offsets {
        let kind = [KIND_EMPTY, KIND_NUMBER, KIND_STRING, KIND_BOOL][random.below(4)];
        let is_formula = may_have_formulas && random.below(3) == 0;
        cells.kinds.push(if is_formula { KIND_EMPTY } else { kind });
        cells.numbers.push(f64::from(index(random.below(2))));

        if !is_formula && kind == KIND_STRING {
            cells.texts.extend(b"text");
            cells.text_ends.push(index(cells.texts.len()));
        }
        cells.styles.push(index(random.below(3)));

        if is_formula {
            let formula = ["=A1+1", "=SUM(B:B)", "=SEQUENCE(2,2)"][random.below(3)];
            cells.formula_offsets.push(offset);
            cells.formulas.push(formula.to_owned());
        }
    }

    cells
}

fn random_write(random: &mut Random) -> Write {
    let first = (random.below(ROWS), random.below(COLUMNS));
    let size = (
        1 + random.below(ROWS - first.0),
        1 + random.below(COLUMNS - first.1),
    );
    let last = (first.0 + size.0 - 1, first.1 + size.1 - 1);

    match random.below(5) {
        0 | 1 => {
            let offsets: Vec<u32> = (0..index(size.0 * size.1)).collect();
            Write::Block {
                first,
                size,
                cells: random_cells(random, &offsets),
            }
        }
        2 => {
            let all = 0..index(ROWS * COLUMNS);
            let offsets: Vec<u32> = all.filter(|_| random.below(6) == 0).collect();
            Write::Sparse {
                cells: random_cells(random, &offsets),
                offsets,
            }
        }
        3 => Write::Clear {
            first,
            last,
            contents: random.below(3) != 0,
            style: random.below(2) == 0,
        },
        _ => Write::Restyle { first, last },
    }
}

fn write(store: &mut CellStore, write: &Write) {
    match write.clone() {
        Write::Block { first, size, cells } => {
            let status = store.set_block_packed(
                0,
                first.0,
                first.1,
                size.0,
                size.1,
                &cells.kinds,
                &cells.numbers,
                &cells.texts,
                &cells.text_ends,
                &cells.styles,
                &cells.formula_offsets,
                cells.formulas,
            );
            assert_eq!(status, 0);
        }

        Write::Sparse { offsets, cells } => {
            let status = store.set_sparse_block(
                0,
                0,
                0,
                ROWS,
                COLUMNS,
                &offsets,
                &cells.kinds,
                &cells.numbers,
                &cells.texts,
                &cells.text_ends,
                &cells.styles,
                &cells.formula_offsets,
                cells.formulas,
            );
            assert_eq!(status, 0);
        }

        Write::Clear {
            first,
            last,
            contents,
            style,
        } => {
            assert!(store.clear_range(0, first.0, first.1, last.0, last.1, contents, style));
        }

        Write::Restyle { first, last } => {
            let old = store.range_style_ids(0, first.0, first.1, last.0, last.1);
            let new: Vec<u32> = old.iter().map(|id| (id + 1) % 4).collect();
            assert!(store.remap_range_styles(0, first.0, first.1, last.0, last.1, &old, &new));
        }
    }
}

fn take_back(store: &mut CellStore, undo: &Undo) -> Undo {
    store.make_confirmed(undo.changes()).unwrap().undo
}

/// The undo of a step, with what is seen before and after it.
struct Step {
    undo: Undo,
    before: Vec<String>,
    after: Vec<String>,
    writes: Vec<Write>,
}

fn begin(store: &mut CellStore, by_peer: bool) {
    if by_peer {
        store.begin_peer_edit();
    } else {
        store.begin_mutation();
    }
}

/// Makes random writes to a store that records and to one that doesn't.
fn random_step(random: &mut Random, stores: &mut [CellStore; 2], by_peer: bool) -> Option<Step> {
    let before = seen(&stores[0]);
    let count = 1 + random.below(3);
    let writes: Vec<_> = (0..count).map(|_| random_write(random)).collect();

    stores[0].record_undo();
    for store in stores.iter_mut() {
        begin(store, by_peer);
        for one in &writes {
            write(store, one);
        }
    }
    let taken = stores[0].take_undo();
    assert!(stores[0].take_undo().is_none(), "it was taken already");
    stores[0].stop_recording_undo();
    for store in stores.iter_mut() {
        store.commit_sources();
    }

    let after = seen(&stores[0]);
    assert_eq!(after, seen(&stores[1]), "{writes:?}");
    let unsaved = stores
        .each_ref()
        .map(|store| store.unsaved_cells(SheetHandle::from_raw(0)));
    assert_eq!(unsaved[0], unsaved[1], "{writes:?}");

    let Some(recorded) = taken else {
        assert_eq!(after, before, "{writes:?}");
        return None;
    };
    assert!(!recorded.has_unloaded_cells);
    Some(Step {
        undo: recorded.undo,
        before,
        after,
        writes,
    })
}

#[test]
fn what_is_recorded_leads_back_and_changes_nothing_else() {
    let mut random = Random(41);
    for round in 0..1_200 {
        let unsaved_max = (round % 2 == 0).then_some(0);
        let mut stores = [store(unsaved_max), store(unsaved_max)];
        if unsaved_max.is_some() {
            stores.iter_mut().for_each(load_all);
        }

        let by_peer = round % 3 == 0;
        let steps: Vec<_> = (0..3)
            .filter_map(|_| random_step(&mut random, &mut stores, by_peer))
            .collect();
        let [recording, _] = &mut stores;
        for step in steps.iter().rev() {
            let writes = &step.writes;
            let redo = take_back(recording, &step.undo);
            assert_eq!(seen(recording), step.before, "undo, {round}: {writes:?}");
            take_back(recording, &redo);
            assert_eq!(seen(recording), step.after, "redo, {round}: {writes:?}");
            take_back(recording, &step.undo);
        }
    }
}

#[test]
fn an_edit_without_room_changes_nothing_and_records_nothing() {
    let mut store = store(Some(3));
    load_all(&mut store);
    let before = seen(&store);

    store.record_undo();
    store.begin_mutation();
    assert!(!store.clear_range(0, 0, 0, 1, 1, true, false));
    assert!(!store.remap_range_styles(0, 0, 0, 1, 1, &[0], &[2]));
    assert!(store.take_undo().is_none());
    assert_eq!(seen(&store), before);

    assert!(store.clear_range(0, 0, 0, 2, 0, true, false));
    assert!(store.take_undo().is_some());
}

/// The clear leaves such cells for the page that brings them.
#[test]
fn an_edit_over_cells_that_are_not_loaded_says_so() {
    let mut store = store(Some(100));
    let before = seen(&store);

    store.record_undo();
    store.begin_mutation();
    assert!(store.clear_range(0, 0, 0, 1, 1, true, true));
    let recorded = store.take_undo().unwrap();
    assert!(recorded.has_unloaded_cells);
    assert!(recorded.undo.changes().is_empty());
    assert_eq!(seen(&store), before);
}
