//! Everything of a store that somebody can read or that decides what the next edit
//! does, for tests that an edit was taken back whole.
//!
//! Each type is taken apart without `..`, so a new field doesn't compile until it is
//! compared or left out here with its reason.

use sheetwrite_document::SheetId;

use crate::convert::u32_from_usize;
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::store::names::Bindings;
use crate::store::CellStore;
use crate::types::KIND_EMPTY;

/// One line for each thing, so that a failed comparison shows what differs.
pub(in crate::store) fn whole_store(store: &CellStore) -> Vec<String> {
    let CellStore {
        sheets,
        tabs,
        objects,
        strings: _,    // compared as cells show them; texts that no cell uses may stay
        text_users: _, // shared with readers outside
        formula_slots,
        formula_results: _,   // only during a calculation
        recalculation: _,     // begins anew with each edit
        graph: _,             // compared by the edits made after it
        conditional_rules: _, // no edit in steps changes them: their owner sends them
        custom_functions: _,  // likewise
        styles: _,            // an undo leaves the numbers of new styles, which no cell has then
        regex_patterns: _,    // compiled again when needed
        edit,
        unsaved_before,
        _formula_templates: _, // one per program
        bindings,
        time: _, // each edit reads the clock anew
        random,
        limits,
        circular,
        keeps_spill_holders,
        spill_holder_changes,
        pivots,
        relationships,
        stored_tables,
    } = store;

    let mut lines = vec![
        format!("edit {edit:?}"),
        format!("random numbers {}", random.state()),
        format!("limits {limits:?}"),
        format!(
            "tabs {:?} in order {:?}",
            tabs.names(),
            tab_ids_in_order(store)
        ),
        format!("objects {}", objects.as_transfer()),
        format!("merges to look at {:?}", objects.moved_merges),
        format!("spill holders {keeps_spill_holders} {spill_holder_changes:?}"),
        format!("unsaved cells are kept {}", !unsaved_before.is_empty()),
        format!("relationships {relationships:?}"),
        format!("stored tables {stored_tables:?}"),
        circular.described(|id| formula_slots.location(id)),
    ];

    let Bindings { names, tables } = bindings;
    lines.extend(names.described());
    lines.extend(tables.iter().map(|table| format!("table {table:?}")));

    if let Some(registry) = pivots.as_deref() {
        lines.extend(registry.described());
        lines.extend(store.pivot_answers_described());
    }
    for (sheet, data) in SheetHandle::enumerate(sheets.iter()) {
        let of_sheet = sheet_lines(store, sheet, data).into_iter();
        lines.extend(of_sheet.map(|line| format!("{sheet:?} {line}")));
    }

    lines
}

/// `None` for a sheet that nobody has given an id.
fn tab_ids_in_order(store: &CellStore) -> Vec<Option<&SheetId>> {
    let order = store.tabs.order();
    order.iter().map(|&sheet| store.tabs.id(sheet)).collect()
}

fn sheet_lines(store: &CellStore, sheet: SheetHandle, data: &SheetData) -> Vec<String> {
    let SheetData {
        cells,
        formulas,
        spill,
        visibility,
    } = data;

    // Cells are compared one by one: how they lie in pages is up to their storage. Blank ones
    // are left out, since a sheet that has grown for an edit keeps its size and shows the same.
    let (rows, columns) = (cells.row_count(), cells.n_cols());
    let places = (0..rows).flat_map(|row| (0..columns).map(move |column| (row, column)));
    let mut lines: Vec<_> = places
        .filter_map(|(row, column)| {
            let cell = store.get_cell(sheet.raw(), row, column);
            let formula = store.formula_source(sheet.raw(), row, column);
            let owner = spill.owner((u32_from_usize(row), u32_from_usize(column)));
            let is_blank = cell.kind() == KIND_EMPTY
                && cell.style() == 0
                && formula.is_none()
                && owner.is_none();
            (!is_blank).then(|| {
                format!(
                    "{row},{column}: {formula:?} {} {} {:?} style {} spilled from {owner:?}",
                    cell.kind(),
                    cell.num().to_bits(),
                    cell.string(),
                    cell.style(),
                )
            })
        })
        .collect();
    lines.push(format!("hidden {visibility:?}"));

    let unsaved_cells = cells.unsaved_cells().into_iter();
    let mut unsaved: Vec<_> = unsaved_cells
        .map(|cell| format!("unsaved {cell:?}"))
        .collect();
    unsaved.sort_unstable();
    lines.append(&mut unsaved);

    // With the tree that is bound to names and tables, and the cells that it reads.
    let entries = formulas.iter(&store.formula_slots);
    lines.extend(entries.map(|(cell, entry)| format!("formula {cell:?}: {}", entry.described())));
    lines.push(format!("waiting {:?}", formulas.dirty()));
    lines.extend(spill.described());

    lines
}
