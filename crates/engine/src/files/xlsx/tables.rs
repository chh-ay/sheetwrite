use sheetwrite_document::{FileProblems, MadeBy, ProblemCode};
use sheetwrite_xlsx::Table;

use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

pub(super) fn attach(
    tables: &[Table],
    store: &mut CellStore,
    sheets: &[SheetHandle],
    problems: &mut FileProblems,
) {
    for (index, table) in tables.iter().enumerate() {
        let id = format!("table-{}", index + 1);
        let is_set = sheets
            .get(table.sheet)
            .is_some_and(|sheet| set_table(&id, table, store, *sheet));
        if !is_set {
            let message = format!(
                "The table {} can't be used here. Its cells were kept.",
                table.name
            );
            let loss = (ProblemCode::TableNotLoaded, message.as_str());
            problems.report_own(loss, more_tables, None);
        }
    }
}

fn more_tables(count: u32) -> String {
    match count {
        1 => "1 more table can't be used here. Its cells were kept.".to_owned(),
        _ => format!("{count} more tables can't be used here. Their cells were kept."),
    }
}

fn set_table(id: &str, table: &Table, store: &mut CellStore, sheet: SheetHandle) -> bool {
    let (first, last) = (table.area.first(), table.area.last());
    let ids = (1..=table.columns.len()).map(|column| format!("column-{column}"));
    let names = table.columns.iter().map(|column| column.name.clone());

    store.set_table(
        id,
        &table.name,
        sheet.raw(),
        usize_from_u32(first.row.index()),
        usize_from_u32(first.col.index()),
        usize_from_u32(last.row.index()),
        usize_from_u32(last.col.index()),
        table.has_header_row,
        table.has_totals_row,
        ids.collect(),
        names.collect(),
        MadeBy::Peer,
    )
}
