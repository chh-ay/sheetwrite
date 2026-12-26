use sheetwrite_document::{FileProblems, ProblemCode};
use sheetwrite_xlsx::DefinedName;

use super::linked_workbooks::LinkedWorkbooks;
use crate::calc::{parse, Ast, NameId, RangeFlags, RefFlags};
use crate::convert::usize_from_u32;
use crate::formula_xlsx::formula_from_file;
use crate::sheet_handle::SheetHandle;
use crate::store::names::{NameInput, NameTarget};
use crate::store::CellStore;

const BUILT_IN: &str = "_xlnm.";

pub(super) fn report_name(problems: &mut FileProblems, name: &str) {
    let message = format!("The name {name} can't be used here.");
    problems.report_own((ProblemCode::NameNotLoaded, &message), more_names, None);
}

fn more_names(count: u32) -> String {
    match count {
        1 => "1 more name can't be used here.".to_owned(),
        _ => format!("{count} more names can't be used here."),
    }
}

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

/// Inserts the names, and returns those to bind.
pub(super) fn attach(
    names: &[DefinedName],
    store: &mut CellStore,
    sheets: &[SheetHandle],
    links: &LinkedWorkbooks,
    problems: &mut FileProblems,
) -> Vec<NameId> {
    let mut ids = Vec::with_capacity(names.len());
    for name in names {
        let inserted = match read_name(name) {
            Reading::Name(shown) => insert(shown, name, store, sheets, links),
            Reading::Derived => continue,
            Reading::Unsupported => None,
        };
        match inserted {
            Some(id) => ids.push(id),
            None => report_name(problems, &name.name),
        }
    }

    ids
}

fn insert(
    shown: &str,
    name: &DefinedName,
    store: &mut CellStore,
    sheets: &[SheetHandle],
    links: &LinkedWorkbooks,
) -> Option<NameId> {
    let scope = match name.sheet {
        None => -1,
        Some(index) => sheets.get(index)?.raw().cast_signed(),
    };

    let parsed = parse(&name.formula).ok();
    let range = parsed.as_ref().and_then(fixed_range).and_then(|fixed| {
        let sheet = store.sheet_called(fixed.sheet)?;
        insert_range(shown, scope, sheet, fixed.corners, store)
    });
    if range.is_some() {
        return range;
    }

    let linked = links.spell(&name.formula);
    if linked.has_unread_link {
        return None;
    }

    let text = &*linked.text;
    let spelled = formula_from_file(text, "");
    let source = format!("={}", spelled.as_deref().unwrap_or(text));
    insert_as(shown, scope, NameTarget::Formula(&source), store)
}

/// `None` also for a range past the sheet's last cell. As a formula, such a name keeps its range
/// without making the sheet larger.
pub(super) fn insert_range(
    name: &str,
    scope: i32,
    on: SheetHandle,
    corners: [usize; 4],
    store: &mut CellStore,
) -> Option<NameId> {
    let sheet = on.raw();
    insert_as(name, scope, NameTarget::Range { sheet, corners }, store)
}

/// Inserts one name; `None` when the workbook can't take it.
pub(super) fn insert_as(
    name: &str,
    scope: i32,
    target: NameTarget<'_>,
    store: &mut CellStore,
) -> Option<NameId> {
    let input = NameInput {
        name,
        scope,
        target,
    };
    store.insert_name(&input).ok()
}

/// A reference such as `Sheet1!$A$1:$B$2`.
pub(super) struct FixedRange<'a> {
    pub(super) sheet: &'a str,
    /// The part after the sheet.
    pub(super) cells: &'a Ast,
    /// The first row and column, then the last ones.
    pub(super) corners: [usize; 4],
}

pub(super) fn fixed_range(ast: &Ast) -> Option<FixedRange<'_>> {
    let Ast::Detached(reference) = ast else {
        return None;
    };
    let (corners, flags) = if let Ast::Cell(row, column, flags) = reference.target {
        let both = RangeFlags {
            start: flags,
            end: flags,
        };
        ([row, column, row, column], both)
    } else if let Ast::Range(r0, c0, r1, c1, flags) = reference.target {
        ([r0, c0, r1, c1], flags)
    } else {
        return None;
    };

    is_fixed(flags).then(|| FixedRange {
        sheet: &reference.sheet.name,
        cells: &reference.target,
        corners: corners.map(usize_from_u32),
    })
}

fn is_fixed(flags: RangeFlags) -> bool {
    [flags.start, flags.end]
        .iter()
        .all(|corner| corner.with_quoted(false) == RefFlags::ABSOLUTE)
}
