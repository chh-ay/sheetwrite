use std::borrow::Cow;

use rustc_hash::FxHashSet;
use sheetwrite_document::{FileProblems, NameNotes, ProblemCode};
use sheetwrite_xlsx::{LinkedName, LinkedSheet, LinkedValue, LinkedWorkbook};

use super::names::{fixed_range, insert_as, report_name, FixedRange};
use super::sheet_size::SheetSize;
use super::{cell_values, ImportError};
use crate::calc::{is_external_sheet, parse, NameId};
use crate::cells::MAX_DENSE_CELLS;
use crate::convert::usize_from_u32;
use crate::formula_xlsx::renamed_workbooks;
use crate::sheet_handle::SheetHandle;
use crate::store::bulk_load::{LoadedFormula, SavedResult};
use crate::store::names::NameTarget;
use crate::store::CellStore;
use crate::types::CellRange;

/// Excel's Euro Currency Tools.
const EURO_TOOLS: &str = "EUROTOOL.XLAM";

/// The other workbooks that formulas read.
#[derive(Debug, Default)]
pub(super) struct LinkedWorkbooks {
    /// In the order of the numbers that a file gives them. `None` for one that can't be read.
    links: Vec<Option<Linked>>,
    /// The addresses of those with a file name that another one has already. Formulas show only the
    /// name, so nothing would tell the two apart.
    ambiguous: Vec<String>,
}

/// A formula of a file with the names of its linked workbooks.
pub(super) struct Spelled<'a> {
    pub(super) text: Cow<'a, str>,
    /// Whether it reads a link that isn't a workbook or wasn't read.
    pub(super) has_unread_link: bool,
}

#[derive(Debug)]
struct Linked {
    /// As formulas show it, such as `Budget 2024.xlsx`.
    name: String,
    workbook: LinkedWorkbook,
}

impl LinkedWorkbooks {
    pub(super) fn new(links: &[Option<LinkedWorkbook>]) -> Self {
        let mut known = Self::default();
        let mut taken = FxHashSet::default();
        for link in links {
            let named = link.as_ref().map(|workbook| Linked {
                name: file_name(&workbook.address),
                workbook: workbook.clone(),
            });
            let is_new = |linked: &Linked| taken.insert(linked.name.to_lowercase());
            let is_ambiguous = !named.as_ref().is_none_or(is_new);

            let (read, left_out) = if is_ambiguous {
                (None, named)
            } else {
                (named, None)
            };
            known.links.push(read);
            let addresses = left_out.map(|linked| linked.workbook.address);
            known.ambiguous.extend(addresses);
        }

        known
    }

    /// `[1]Annual!C10` as `[Budget.xlsx]Annual!C10`.
    pub(super) fn spell<'a>(&self, formula: &'a str) -> Spelled<'a> {
        let mut has_unread_link = false;
        let changed = renamed_workbooks(formula, |written| {
            let number: usize = written.parse().ok()?;
            // `[0]!Rate` is a name of this workbook.
            let index = number.checked_sub(1)?;
            let link = self.links.get(index);
            let name = link
                .and_then(Option::as_ref)
                .map(|linked| linked.name.clone());
            has_unread_link |= name.is_none();
            name
        });

        let text = changed.map(|named| self.without_euro_tools(named));
        Spelled {
            text: text.map_or(Cow::Borrowed(formula), Cow::Owned),
            has_unread_link,
        }
    }

    /// Excel calls EUROCONVERT through a link to its add-in; here it is a function like any other.
    fn without_euro_tools(&self, formula: String) -> String {
        let mut links = self.links.iter().flatten();
        let Some(tools) = links.find(|linked| linked.name.eq_ignore_ascii_case(EURO_TOOLS)) else {
            return formula;
        };

        let call = format!("{}!EUROCONVERT(", tools.name);
        let parts = formula.split('"').enumerate().map(|(index, part)| {
            // Every second part is a text in quotes.
            if index % 2 == 0 {
                Cow::Owned(part.replace(&call, "EUROCONVERT("))
            } else {
                Cow::Borrowed(part)
            }
        });
        parts.collect::<Vec<_>>().join("\"")
    }

    /// Adds the saved cells and inserts the names, and returns the names to bind.
    pub(super) fn attach(
        &self,
        store: &mut CellStore,
        problems: &mut FileProblems,
    ) -> Result<Vec<NameId>, ImportError> {
        for address in &self.ambiguous {
            let message = format!(
                "Two linked workbooks have the same file name, so {address} can't be used."
            );
            problems.report((ProblemCode::LinkedWorkbookNotLoaded, &message), None);
        }

        let mut inserted = Vec::new();
        for linked in self.links.iter().flatten() {
            linked.attach_sheets(store, problems)?;
            linked.insert_names(store, &mut inserted, problems);
        }

        Ok(inserted)
    }
}

impl Linked {
    fn attach_sheets(
        &self,
        store: &mut CellStore,
        problems: &mut FileProblems,
    ) -> Result<(), ImportError> {
        // A formula that reads a sheet that isn't there is `#REF!`, as it is in Excel.
        for sheet in self.workbook.sheets.iter().filter(|sheet| !sheet.is_unread) {
            let is_there = store
                .sheet_called(&format!("[{}]{}", self.name, sheet.name))
                .is_some();
            if !is_there && !attach_sheet(&self.name, sheet, store)? {
                let message = format!(
                    "The saved values of [{}]{} take too much space and were left out.",
                    self.name, sheet.name
                );
                problems.report((ProblemCode::LinkedValuesNotLoaded, &message), None);
            }
        }

        Ok(())
    }

    fn insert_names(
        &self,
        store: &mut CellStore,
        inserted: &mut Vec<NameId>,
        problems: &mut FileProblems,
    ) {
        for name in &self.workbook.names {
            if let Some(id) = self.insert_name(name, store) {
                inserted.push(id);
            } else {
                let shown = format!("{}!{}", self.name, name.name);
                report_name(problems, &shown);
            }
        }
    }

    fn insert_name(&self, name: &LinkedName, store: &mut CellStore) -> Option<NameId> {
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
        let FixedRange {
            sheet: saved_sheet,
            corners: saved,
        } = fixed_range(&parse(&name.formula).ok()?)?;
        let [first_row, first_column, last_row, last_column] = saved;
        let handle = store.sheet_called(&format!("[{}]{saved_sheet}", self.name))?;

        // Cells past the last one with a value are blank.
        let cells = &store.sheets[handle].cells;
        let corners = [
            first_row,
            first_column,
            last_row.min(cells.row_count() - 1).max(first_row),
            last_column.min(cells.n_cols() - 1).max(first_column),
        ];
        let sheet = handle.raw();
        let target = NameTarget::Range { sheet, corners };
        insert_as(&shown, -1, target, NameNotes::default(), store)
    }
}

/// A larger range gets room for its first cell only, and then ends with the saved cells.
const WHOLE_RANGE_CELLS_MAX: u64 = 100_000;

/// Excel saves the cells of a linked workbook that the file's formulas read, but not the blank
/// ones. So those are known to be blank, unlike the rest of a linked sheet.
pub(super) fn make_room_for_read_cells(formulas: &[Vec<LoadedFormula>], store: &mut CellStore) {
    let is_linked: Vec<bool> = SheetHandle::enumerate(store.sheets.iter())
        .map(|(sheet, _)| is_external_sheet(&store.tabs.names()[sheet]))
        .collect();
    if !is_linked.contains(&true) {
        return;
    }

    let entries = formulas
        .iter()
        .flatten()
        .filter_map(|formula| formula.entry.as_ref());
    for entry in entries {
        let cells = entry.reads.cells.iter();
        let ranges = entry.reads.ranges.iter();
        let read = cells
            .map(|cell| (cell.sheet, (cell.row, cell.column)))
            .chain(ranges.map(|range| (range.sheet, corner_to_hold(range))));
        for (sheet, (row, column)) in read.filter(|(sheet, _)| is_linked[sheet.index()]) {
            // A cell too far away stays unknown.
            _ = store.grow_to_hold(sheet, (usize_from_u32(row), usize_from_u32(column)));
        }
    }
}

fn corner_to_hold(range: &CellRange) -> (u32, u32) {
    let rows = u64::from(range.row_end - range.row_start) + 1;
    let columns = u64::from(range.col_end - range.col_start) + 1;
    if rows * columns <= WHOLE_RANGE_CELLS_MAX {
        (range.row_end, range.col_end)
    } else {
        (range.row_start, range.col_start)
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

    let fits = size.cells() <= MAX_DENSE_CELLS;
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
