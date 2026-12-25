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
    for table in tables {
        let is_set = sheets
            .get(table.sheet)
            .is_some_and(|sheet| set_table(table, store, *sheet));
        if !is_set {
            let message = format!(
                "The table {} can't be used here. Its cells were kept.",
                table.name
            );
            problems.report((ProblemCode::TableNotLoaded, &message), None);
        }
    }
}

fn set_table(table: &Table, store: &mut CellStore, sheet: SheetHandle) -> bool {
    let (first, last) = (table.area.first(), table.area.last());
    let columns = table.columns.iter();
    let ids = columns.clone().map(|column| column.id.as_str().to_owned());
    let names = columns.map(|column| column.name.clone());

    store.set_table(
        table.id.as_str(),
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
