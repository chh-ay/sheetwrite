use sheetwrite_xlsx::DefinedName;

use super::linked_workbooks::LinkedWorkbooks;
use super::LoadProblem;
use crate::calc::{parse, Ast, RangeFlags, RefFlags};
use crate::convert::usize_from_u32;
use crate::formula_xlsx::formula_from_file;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

const BUILT_IN: &str = "_xlnm.";

enum Reading<'a> {
    Name(&'a str),
    /// Belongs to something else that the file holds too.
    Derived,
    Unsupported,
}

fn read_name(name: &DefinedName) -> Reading<'_> {
    let Some(built_in) = name.name.strip_prefix(BUILT_IN) else {
        let is_of_query = name.is_hidden && is_query_name(&name.name);
        return if is_of_query {
            Reading::Derived
        } else {
            Reading::Name(&name.name)
        };
    };

    // The Name Manager shows these two without the prefix.
    match built_in {
        "Print_Area" | "Print_Titles" if name.sheet.is_some() => Reading::Name(built_in),
        "_FilterDatabase" => Reading::Derived,
        _ => Reading::Unsupported,
    }
}

/// Excel makes these itself for each query table and each connection of the data model.
fn is_query_name(name: &str) -> bool {
    let number = name.strip_prefix("ExternalData_");
    name.starts_with("_xlcn.")
        || number.is_some_and(|digits| {
            !digits.is_empty() && digits.bytes().all(|digit| digit.is_ascii_digit())
        })
}

pub(super) fn attach(
    names: &[DefinedName],
    store: &mut CellStore,
    sheets: &[SheetHandle],
    links: &LinkedWorkbooks,
    problems: &mut Vec<LoadProblem>,
) {
    for name in names {
        let is_kept = match read_name(name) {
            Reading::Name(shown) => define(shown, name, store, sheets, links),
            Reading::Derived => true,
            Reading::Unsupported => false,
        };
        if !is_kept {
            problems.push(LoadProblem::Name(name.name.clone()));
        }
    }
}

fn define(
    shown: &str,
    name: &DefinedName,
    store: &mut CellStore,
    sheets: &[SheetHandle],
    links: &LinkedWorkbooks,
) -> bool {
    let scope = match name.sheet.map(|sheet| sheets.get(sheet)) {
        None => -1,
        Some(Some(sheet)) => sheet.raw() as i32,
        Some(None) => return false,
    };

    let range = parse(&name.formula).ok().and_then(|ast| fixed_range(&ast));
    if let Some((sheet, [first_row, first_column, last_row, last_column])) = range {
        // A range past the sheet's last cell stays a formula, so that it doesn't make the sheet
        // larger.
        let is_set = store.sheet_called(&sheet).is_some_and(|handle| {
            store.set_named_range(
                shown,
                scope,
                handle.raw(),
                first_row,
                first_column,
                last_row,
                last_column,
            )
        });
        if is_set {
            return true;
        }
    }

    let linked = links.spell(&name.formula);
    let text = linked.as_deref().unwrap_or(&name.formula);
    let spelled = formula_from_file(text, true);
    store.set_named_formula(
        shown,
        scope,
        &format!("={}", spelled.as_deref().unwrap_or(text)),
    )
}

/// The sheet, and the first and last row and column, of a reference such as `Sheet1!$A$1:$B$2`.
pub(super) fn fixed_range(ast: &Ast) -> Option<(String, [usize; 4])> {
    let (sheet, corners) = match ast {
        Ast::SheetCell(cell) if cell.flags.with_quoted(false) == RefFlags::ABSOLUTE => {
            (&cell.sheet, [cell.row, cell.column, cell.row, cell.column])
        }
        Ast::SheetRange(range) if is_fixed(range.flags) => (
            &range.sheet,
            [
                range.row_start,
                range.col_start,
                range.row_end,
                range.col_end,
            ],
        ),
        _ => return None,
    };

    Some((sheet.name.clone(), corners.map(usize_from_u32)))
}

fn is_fixed(flags: RangeFlags) -> bool {
    [flags.start, flags.end]
        .iter()
        .all(|corner| corner.with_quoted(false) == RefFlags::ABSOLUTE)
}
