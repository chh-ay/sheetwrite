//! Everything of a store that somebody can read or that decides what the next edit
//! does, for tests that an edit was taken back whole.

use crate::convert::u32_from_usize;
use crate::graph::DirtyRect;
use crate::sheet_handle::SheetHandle;
use crate::store::names::DefinedName;
use crate::store::CellStore;

/// One line for each thing, so that a failed comparison shows what differs. Without
/// the texts that no cell uses any more.
pub(in crate::store) fn whole_store(store: &CellStore) -> Vec<String> {
    let mut lines = vec![
        format!("edit {:?}", store.edit),
        format!("clock {}", store.volatile_serial.to_bits()),
        format!("random numbers {}", store.random.state()),
        format!("circular revision {}", store.circular.revision()),
        format!("spill holders {:?}", store.spill_holder_changes),
        format!("open undo record {}", store.undo_record.is_some()),
        format!("tabs {:?}", store.tabs.names()),
        format!("objects {}", store.objects.as_transfer()),
    ];
    let loops = store.circular.spill_loops().iter();
    lines.extend(loops.map(|formulas| {
        let places = formulas.iter().map(|&id| store.formula_slots.location(id));
        format!("spill loop {:?}", places.collect::<Vec<_>>())
    }));
    for sheet in SheetHandle::all(&store.sheets) {
        add_cells(store, sheet, &mut lines);
        add_calculation(store, sheet, &mut lines);
    }

    let tables = store.bindings.tables.iter();
    lines.extend(tables.map(|table| format!("table {table:?}")));
    let names = store.bindings.names.definitions();
    lines.extend(names.map(|(scope, name, definition)| {
        let meaning = match definition {
            DefinedName::Range(range) => format!(
                "{:?} {},{} to {},{}",
                range.sheet, range.row_start, range.col_start, range.row_end, range.col_end
            ),
            DefinedName::Formula(_) => "a formula".to_owned(),
        };
        format!("name {name} in {scope:?}: {meaning}")
    }));
    let formulas = store.named_formula_sources();
    lines.extend(
        formulas.map(|(scope, name, source)| format!("name {name} in {scope:?}: {source}")),
    );
    let pivots = store.pivots.as_deref().into_iter();
    lines.extend(pivots.flat_map(|registry| registry.described()));

    lines
}

fn add_cells(store: &CellStore, sheet: SheetHandle, lines: &mut Vec<String>) {
    let data = &store.sheets[sheet];
    let (rows, columns) = (data.cells.row_count(), data.cells.n_cols());
    lines.push(format!("{sheet:?} has {rows} rows, {columns} columns"));

    let places = (0..rows).flat_map(|row| (0..columns).map(move |column| (row, column)));
    lines.extend(places.map(|(row, column)| {
        let cell = store.get_cell(sheet.raw(), row, column);
        let place = (u32_from_usize(row), u32_from_usize(column));
        format!(
            "{sheet:?} {row},{column}: {:?} {} {} {:?} style {} spilled from {:?}",
            store.formula_source(sheet.raw(), row, column),
            cell.kind(),
            cell.num().to_bits(),
            cell.string(),
            cell.style(),
            data.spill.owner(place)
        )
    }));

    let unsaved_cells = data.cells.unsaved_cells().into_iter();
    let mut unsaved: Vec<_> = unsaved_cells
        .map(|cell| format!("{sheet:?} unsaved {cell:?}"))
        .collect();
    unsaved.sort_unstable();
    lines.append(&mut unsaved);
}

fn add_calculation(store: &CellStore, sheet: SheetHandle, lines: &mut Vec<String>) {
    let data = &store.sheets[sheet];
    let whole_sheet = DirtyRect {
        row_start: 0,
        col_start: 0,
        row_end: u32_from_usize(data.cells.row_count().saturating_sub(1)),
        col_end: u32_from_usize(data.cells.n_cols().saturating_sub(1)),
    };
    let complete = data.spill.complete_over(whole_sheet);
    let mut spills: Vec<_> = data
        .spill
        .anchors()
        .map(|anchor| {
            let is_complete = complete.contains(&anchor);
            let range = data.spill.attempt(anchor);
            format!("{sheet:?} spill {anchor:?}: {range:?} complete {is_complete}")
        })
        .collect();
    spills.sort_unstable();
    lines.append(&mut spills);

    let circular_ids = store.circular.formulas().ids();
    let mut circular: Vec<_> = circular_ids
        .filter_map(|id| store.formula_slots.location(id))
        .filter(|key| key.sheet == sheet)
        .map(|key| format!("{sheet:?} circular {:?}", key.local()))
        .collect();
    circular.sort_unstable();
    lines.append(&mut circular);

    lines.push(format!("{sheet:?} waiting {:?}", data.formulas.dirty()));
}
