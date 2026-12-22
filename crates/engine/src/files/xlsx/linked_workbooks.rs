use sheetwrite_xlsx::{LinkedName, LinkedSheet, LinkedValue, LinkedWorkbook};

use super::names::fixed_range;
use super::{ImportError, LoadProblem};
use crate::calc::parse;
use crate::cells::encode_num;
use crate::convert::usize_from_u32;
use crate::formula_xlsx::renamed_workbooks;
use crate::sheet_handle::SheetHandle;
use crate::store::bulk_load::{LoadedFormula, SavedResult};
use crate::store::CellStore;
use crate::types::{KIND_BOOL, KIND_ERROR, KIND_NUMBER};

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

    pub(super) fn attach(
        &self,
        store: &mut CellStore,
        problems: &mut Vec<LoadProblem>,
    ) -> Result<(), ImportError> {
        for linked in self.0.iter().flatten() {
            for sheet in &linked.workbook.sheets {
                if !attach_sheet(&linked.name, sheet, store)? {
                    let name = format!("[{}]{}", linked.name, sheet.name);
                    problems.push(LoadProblem::LinkedValues(name));
                }
            }

            for name in &linked.workbook.names {
                if !linked.define(name, store) {
                    let shown = format!("{}!{}", linked.name, name.name);
                    problems.push(LoadProblem::Name(shown));
                }
            }
        }

        Ok(())
    }
}

impl Linked {
    fn define(&self, name: &LinkedName, store: &mut CellStore) -> bool {
        let scope = match name.sheet.map(|index| self.workbook.sheets.get(index)) {
            None => "",
            Some(Some(sheet)) => &sheet.name,
            Some(None) => return false,
        };
        let shown = format!(
            "'[{}]{}'!{}",
            self.name.replace('\'', "''"),
            scope.replace('\'', "''"),
            name.name
        );

        // The file keeps values only for cells, so a name of anything else can't be calculated.
        let range = parse(&name.formula).ok().and_then(|ast| fixed_range(&ast));
        let Some((sheet, [first_row, first_column, last_row, last_column])) = range else {
            return false;
        };
        let Some(handle) = store.sheet_called(&format!("[{}]{sheet}", self.name)) else {
            return false;
        };

        // Cells past the last one with a value are blank.
        let cells = &store.sheets[handle].cells;
        let last_row = last_row.min(cells.row_count() - 1).max(first_row);
        let last_column = last_column.min(cells.n_cols() - 1).max(first_column);
        store.set_named_range(
            &shown,
            -1,
            handle.raw(),
            first_row,
            first_column,
            last_row,
            last_column,
        )
    }
}

/// `false` when its cells lie too far apart.
fn attach_sheet(
    book: &str,
    sheet: &LinkedSheet,
    store: &mut CellStore,
) -> Result<bool, ImportError> {
    let (rows, columns) = sheet.cells.iter().fold((1, 1), |(rows, columns), cell| {
        (
            rows.max(usize_from_u32(cell.at.row.index()) + 1),
            columns.max(usize_from_u32(cell.at.col.index()) + 1),
        )
    });
    let fits = rows.saturating_mul(columns) <= SHEET_SIZE_MAX;
    let (rows, columns) = if fits { (rows, columns) } else { (1, 1) };
    let handle = store
        .new_external_sheet(book, &sheet.name, columns, rows)
        .map_err(ImportError::Store)?;
    if !fits {
        return Ok(false);
    }

    for cell in &sheet.cells {
        let value = match &cell.value {
            LinkedValue::Number(number) => SavedResult::Value(KIND_NUMBER, encode_num(*number)),
            LinkedValue::Bool(is_true) => {
                SavedResult::Value(KIND_BOOL, encode_num(f64::from(u8::from(*is_true))))
            }
            LinkedValue::Text(text) => SavedResult::Text(text.clone()),
            LinkedValue::Error(error) => SavedResult::Value(KIND_ERROR, error.slot() as u64),
        };
        store.load_formula(
            SheetHandle::from_raw(handle),
            LoadedFormula {
                row: usize_from_u32(cell.at.row.index()),
                column: usize_from_u32(cell.at.col.index()),
                entry: None,
                style: 0,
                saved: Some(value),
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
        let escaped = (byte == b'%')
            .then(|| {
                after
                    .get(..2)
                    .and_then(|digits| std::str::from_utf8(digits).ok())
            })
            .flatten()
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        bytes.push(escaped.unwrap_or(byte));
        rest = if escaped.is_some() {
            &after[2..]
        } else {
            after
        };
    }

    String::from_utf8(bytes).unwrap_or_else(|_| name.to_owned())
}
