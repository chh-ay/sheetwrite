use std::borrow::Cow;

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_document::{
    FileProblems, LinkedName as NameInDocument, LinkedNameFormula, LinkedNames,
    LinkedSheet as SheetInDocument, LinkedSheets, LinkedWorkbook as InDocument,
    LinkedWorkbookAddress, NameInLink, ObjectId, ProblemCode, SheetId,
};
use sheetwrite_xlsx::{LinkedName, LinkedSheet, LinkedValue, LinkedWorkbook};

use super::names::{fixed_range, report_name, FixedRange};
use super::sheet_size::SheetSize;
use super::{cell_values, ImportError};
use crate::calc::parse;
use crate::cells::MAX_DENSE_CELLS;
use crate::formula_xlsx::renamed_workbooks;
use crate::sheet_handle::SheetHandle;
use crate::store::bulk_load::{LoadedFormula, SavedResult};
use crate::store::CellStore;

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
            let link = number
                .checked_sub(1)
                .and_then(|index| self.links.get(index));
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

    /// Puts them into the document, with their saved values in sheets of the store.
    pub(super) fn attach(
        &self,
        store: &mut CellStore,
        problems: &mut FileProblems,
    ) -> Result<(), ImportError> {
        for address in &self.ambiguous {
            let message = format!(
                "Two linked workbooks have the same file name, so {address} can't be used."
            );
            problems.report((ProblemCode::LinkedWorkbookNotLoaded, &message), None);
        }

        let mut workbooks = Vec::with_capacity(self.links.len());
        let mut sheets = FxHashMap::default();
        for (number, linked) in (1..).zip(&self.links) {
            let Some(linked) = linked else {
                continue;
            };
            let Some(workbook) = linked.in_document(number, problems) else {
                let message = format!("The linked workbook {} can't be used.", linked.name);
                problems.report((ProblemCode::LinkedWorkbookNotLoaded, &message), None);
                continue;
            };

            let ids = workbook.sheets.as_slice().iter().map(|own| own.id.clone());
            for (sheet_id, sheet) in ids.zip(&linked.workbook.sheets) {
                sheets.insert(sheet_id, (linked, sheet));
            }
            workbooks.push(workbook);
        }

        let size_of = |sheet_id: &SheetId| {
            let size = sheets.get(sheet_id).map(|(_, sheet)| size_of_saved(sheet));
            let kept = size.filter(fits).unwrap_or(SheetSize::ONE_CELL);
            (kept.columns, kept.rows)
        };
        store
            .open_linked_workbooks(workbooks, &size_of)
            .map_err(|_no_room| {
                ImportError::Store("The linked workbooks take too much space.".to_owned())
            })?;

        for linked in self.links.iter().flatten() {
            linked.fill_sheets(store, problems);
        }
        Ok(())
    }
}

impl Linked {
    /// `None` when Excel couldn't have made it. The document holds only names that can be read.
    fn in_document(&self, number: usize, problems: &mut FileProblems) -> Option<InDocument> {
        let own_id = format!("linked-workbook-{number}");
        let ids = (1..).map(|sheet| SheetId::new(&format!("{own_id}-sheet-{sheet}")));
        let sheets = self.workbook.sheets.iter().zip(ids).map(|(sheet, id)| {
            Some(SheetInDocument {
                id: id?,
                name: NameInLink::new(&sheet.name)?,
                is_unread: sheet.is_unread,
            })
        });
        let known: Vec<_> = sheets.collect::<Option<_>>()?;

        let mut names = Vec::with_capacity(self.workbook.names.len());
        for name in &self.workbook.names {
            if let Some(readable) = self.name_in_document(name, &known) {
                names.push(readable);
            } else {
                report_name(problems, &format!("{}!{}", self.name, name.name));
            }
        }

        Some(InDocument {
            id: ObjectId::new(&own_id)?,
            name: NameInLink::new(&self.name)?,
            address: LinkedWorkbookAddress::new(&self.workbook.address)?,
            names: LinkedNames::new(names)?,
            sheets: LinkedSheets::new(known)?,
        })
    }

    /// The file keeps values only for cells, so a name of anything else can't be calculated.
    fn name_in_document(
        &self,
        name: &LinkedName,
        sheets: &[SheetInDocument],
    ) -> Option<NameInDocument> {
        let FixedRange { sheet: saved, .. } = fixed_range(&parse(&name.formula).ok()?)?;
        let is_saved = |sheet: &LinkedSheet| sheet.name.eq_ignore_ascii_case(&saved);
        let on = self.workbook.sheets.iter().find(|sheet| is_saved(sheet))?;
        if on.is_unread {
            return None;
        }

        Some(NameInDocument {
            name: NameInLink::new(&name.name)?,
            sheet_id: match name.sheet {
                None => None,
                Some(index) => Some(sheets.get(index)?.id.clone()),
            },
            formula: LinkedNameFormula::new(&name.formula)?,
        })
    }

    fn fill_sheets(&self, store: &mut CellStore, problems: &mut FileProblems) {
        for sheet in self.workbook.sheets.iter().filter(|sheet| !sheet.is_unread) {
            let shown = format!("[{}]{}", self.name, sheet.name);
            if !fits(&size_of_saved(sheet)) {
                let message =
                    format!("The saved values of {shown} take too much space and were left out.");
                problems.report((ProblemCode::LinkedValuesNotLoaded, &message), None);
            } else if let Some(handle) = store.sheet_called(&shown) {
                fill_sheet(handle, sheet, store);
            }
        }
    }
}

fn size_of_saved(sheet: &LinkedSheet) -> SheetSize {
    let mut size = SheetSize::ONE_CELL;
    for cell in &sheet.cells {
        size.reach(cell.at.row.index(), cell.at.col.index());
    }

    size
}

/// Whether its cells don't lie too far apart.
const fn fits(size: &SheetSize) -> bool {
    size.cells() <= MAX_DENSE_CELLS
}

fn fill_sheet(handle: SheetHandle, sheet: &LinkedSheet, store: &mut CellStore) {
    for cell in &sheet.cells {
        let saved = match &cell.value {
            LinkedValue::Text(text) => SavedResult::Text(text.clone()),
            LinkedValue::Number(number) => cell_values::number(*number).into(),
            LinkedValue::Bool(is_true) => cell_values::boolean(*is_true).into(),
            LinkedValue::Error(error) => cell_values::error(*error).into(),
        };
        store.load_formula(
            handle,
            LoadedFormula {
                at: (cell.at.row.index(), cell.at.col.index()),
                entry: None,
                style: 0,
                saved: Some(saved),
            },
        );
    }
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
