use sheetwrite_document::{FileProblems, MadeBy, ProblemCode, Table};
use sheetwrite_xlsx::FileTable;

use super::formulas::ObjectFormulaReader;
use super::linked_workbooks::LinkedWorkbooks;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

/// Puts the tables in. One that the sheet has already, by its name, keeps its ids and gets all that
/// the file says. The names of the workbook are there already. A formula can name any of the tables,
/// so the formulas come when all of them are there.
pub(super) fn attach(
    tables: &[FileTable],
    links: &LinkedWorkbooks,
    store: &mut CellStore,
    sheets: &[Option<SheetHandle>],
    problems: &mut FileProblems,
) {
    let mut with_formulas = Vec::new();
    for table in tables {
        let Some(Some(sheet)) = sheets.get(table.sheet).copied() else {
            // Its sheet was left out.
            continue;
        };

        let mut own = table.clone();
        let known = store.table_on(sheet, table.table.name.as_str());
        if let Some(same) = known.and_then(|there| table.table.with_ids_of(there)) {
            own.table = same;
        }
        match store.put_table(sheet, own.table.clone(), MadeBy::Peer) {
            Ok(()) if own.has_formulas() => with_formulas.push((sheet, own)),
            Ok(()) => {}
            Err(refusal) => {
                let message = format!(
                    "The table {} can't be used here. {} Its cells were kept.",
                    table.table.name.as_str(),
                    refusal.message()
                );
                problems.report((ProblemCode::TableNotLoaded, &message), None);
            }
        }
    }

    let formulas = ObjectFormulaReader::new(links, store);
    let complete: Vec<_> = with_formulas
        .into_iter()
        .map(|(sheet, table)| {
            let complete = with_its_formulas(&table, sheet, &formulas, problems);
            (sheet, complete)
        })
        .collect();
    for (sheet, table) in complete {
        let name = table.name.clone();
        if let Err(refusal) = store.put_table(sheet, table, MadeBy::Peer) {
            let message = format!(
                "The table {} has columns whose formulas can't be used here. {} New rows don't get them.",
                name.as_str(),
                refusal.message()
            );
            problems.report((ProblemCode::FormulaNotLoaded, &message), None);
        }
    }
}

fn with_its_formulas(
    table: &FileTable,
    sheet: SheetHandle,
    formulas: &ObjectFormulaReader<'_>,
    problems: &mut FileProblems,
) -> Table {
    let name = table.table.name.as_str();
    table.with_formulas(|formula, at| {
        let read = formulas.read(formula, name, sheet, at);
        if read.is_none() {
            let message = format!(
                "The table {name} has a column whose formula can't be used here. New rows don't get it."
            );
            problems.report((ProblemCode::FormulaNotLoaded, &message), None);
        }

        read
    })
}
