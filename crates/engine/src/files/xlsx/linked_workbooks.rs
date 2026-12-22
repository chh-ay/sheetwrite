use sheetwrite_xlsx::{LinkedName, LinkedSheet, LinkedValue, LinkedWorkbook};

use super::names::{fixed_range, FixedRange};
use super::sheet_size::SheetSize;
use super::{cell_values, ImportError, LoadProblem};
use crate::calc::parse;
use crate::formula_xlsx::renamed_workbooks;
use crate::sheet_handle::SheetHandle;
use crate::store::bulk_load::{LoadedFormula, SavedResult};
use crate::store::CellStore;

/// Rows times columns. A linked sheet has few cells, but they can lie far apart.
const SHEET_SIZE_MAX: usize = 5_000_000;

/// The other workbooks that formulas read, in the order of the numbers that a file gives them.
#[derive(Debug)]
pub(super) struct LinkedWorkbooks(Vec<Option<Linked>>);

#[derive(Debug)]
struct Linked {
    /// As formulas show it, such as `Budget 2024.xlsx`.
    name: String,
    workbook: LinkedWorkbook,
}

impl LinkedWorkbooks {
    pub(super) fn new(links: &[Option<LinkedWorkbook>]) -> Self {
        let named = |link: &LinkedWorkbook| Linked {
            name: file_name(&link.address),
            workbook: link.clone(),
        };
        Self(links.iter().map(|link| link.as_ref().map(named)).collect())
    }

    /// `[1]Annual!C10` as `[Budget.xlsx]Annual!C10`, or `None` when nothing changes.
    pub(super) fn spell(&self, formula: &str) -> Option<String> {
        if self.0.is_empty() {
            return None;
        }

        renamed_workbooks(formula, |number| {
            let index = number.parse::<usize>().ok()?.checked_sub(1)?;
            let linked = self.0.get(index)?.as_ref()?;
            Some(linked.name.clone())
        })
    }

    /// Adds the saved cells and inserts the names, and returns the keys to bind them by.
    pub(super) fn attach(
        &self,
        store: &mut CellStore,
        problems: &mut Vec<LoadProblem>,
    ) -> Result<Vec<String>, ImportError> {
        let mut keys = Vec::new();
        for linked in self.0.iter().flatten() {
            linked.attach_sheets(store, problems)?;
            linked.insert_names(store, &mut keys, problems);
        }

        Ok(keys)
    }
}

impl Linked {
    fn attach_sheets(
        &self,
        store: &mut CellStore,
        problems: &mut Vec<LoadProblem>,
    ) -> Result<(), ImportError> {
        for sheet in &self.workbook.sheets {
            if !attach_sheet(&self.name, sheet, store)? {
                let name = format!("[{}]{}", self.name, sheet.name);
                problems.push(LoadProblem::LinkedValues(name));
            }
        }

        Ok(())
    }

    fn insert_names(
        &self,
        store: &mut CellStore,
        keys: &mut Vec<String>,
        problems: &mut Vec<LoadProblem>,
    ) {
        for name in &self.workbook.names {
            if let Some(key) = self.insert_name(name, store) {
                keys.push(key);
            } else {
                let shown = format!("{}!{}", self.name, name.name);
                problems.push(LoadProblem::Name(shown));
            }
        }
    }

    fn insert_name(&self, name: &LinkedName, store: &mut CellStore) -> Option<String> {
        let scope = match name.sheet {
            None => "",
            Some(index) => &self.workbook.sheets.get(index)?.name,
        };
        let shown = format!(
            "'[{}]{}'!{}",
            self.name.replace('\'', "''"),
            scope.replace('\'', "''"),
            name.name
        );

        // The file keeps values only for cells, so a name of anything else can't be calculated.
        let FixedRange { sheet, corners } = fixed_range(&parse(&name.formula).ok()?)?;
        let [first_row, first_column, last_row, last_column] = corners;
        let handle = store.sheet_called(&format!("[{}]{sheet}", self.name))?;

        // Cells past the last one with a value are blank.
        let cells = &store.sheets[handle].cells;
        let within = [
            first_row,
            first_column,
            last_row.min(cells.row_count() - 1).max(first_row),
            last_column.min(cells.n_cols() - 1).max(first_column),
        ];
        store.insert_named_range(&shown, -1, handle, within)
    }
}

/// `false` when its cells lie too far apart.
fn attach_sheet(
    book: &str,
    sheet: &LinkedSheet,
    store: &mut CellStore,
) -> Result<bool, ImportError> {
    let mut size = SheetSize::ONE_CELL;
    for cell in &sheet.cells {
        size.reach(cell.at.row.index(), cell.at.col.index());
    }

    let fits = size.cells() <= SHEET_SIZE_MAX;
    let held = if fits { size } else { SheetSize::ONE_CELL };
    let handle = store
        .new_external_sheet(book, &sheet.name, held.columns, held.rows)
        .map_err(ImportError::Store)?;
    if !fits {
        return Ok(false);
    }

    for cell in &sheet.cells {
        let saved = match &cell.value {
            LinkedValue::Text(text) => SavedResult::Text(text.clone()),
            LinkedValue::Number(number) => cell_values::number(*number).into(),
            LinkedValue::Bool(is_true) => cell_values::boolean(*is_true).into(),
            LinkedValue::Error(error) => cell_values::error(*error).into(),
        };
        store.load_formula(
            SheetHandle::from_raw(handle),
            LoadedFormula {
                at: (cell.at.row.index(), cell.at.col.index()),
                entry: None,
                style: 0,
                saved: Some(saved),
            },
        );
    }

    Ok(true)
}

/// The last part of a path or web address, with `%20` and the like decoded.
fn file_name(address: &str) -> String {
    let name = address.rsplit(['/', '\\']).next().unwrap_or(address);
    let mut bytes = Vec::with_capacity(name.len());
    let mut rest = name.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        let digits = after.get(..2).filter(|_| byte == b'%');
        let escaped = digits
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        bytes.push(escaped.unwrap_or(byte));
        rest = if escaped.is_some() {
            &after[2..]
        } else {
            after
        };
    }

    String::from_utf8(bytes).unwrap_or_else(|_| name.to_owned())
}
