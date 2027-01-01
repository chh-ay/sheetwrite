use sheetwrite_document::{FileProblems, NameNotes, ProblemCode, ShortText};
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
    problems.report((ProblemCode::NameNotLoaded, &message), None);
}

enum Reading<'a> {
    Name(&'a str),
    /// Belongs to something else that the file holds too.
    Derived,
    Unsupported,
}

fn read_name(name: &DefinedName) -> Reading<'_> {
    let Some(built_in) = name.name.strip_prefix(BUILT_IN) else {
        let is_derived =
            name.is_hidden && (is_query_name(&name.name) || name.name.starts_with(MARKS));
        return if is_derived {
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

/// Lists the cells that the data in Sheetwrite's own hidden sheet belongs to, so that they move along
/// in another program.
const MARKS: &str = "_sheetwrite_marks_";

/// Excel makes these itself for each query table and each connection of the data model.
fn is_query_name(name: &str) -> bool {
    let number = name.strip_prefix("ExternalData_");
    name.starts_with("_xlcn.")
        || number.is_some_and(|digits| {
            !digits.is_empty() && digits.bytes().all(|digit| digit.is_ascii_digit())
        })
}

/// Inserts the names that aren't there yet, and returns those to bind.
pub(super) fn attach(
    names: &[DefinedName],
    store: &mut CellStore,
    sheets: &[Option<SheetHandle>],
    links: &LinkedWorkbooks,
    problems: &mut FileProblems,
) -> Vec<NameId> {
    let mut ids = Vec::with_capacity(names.len());
    for name in names {
        let own_sheet = name.sheet.map(|index| sheets.get(index).copied());
        let scope = match own_sheet {
            None => Some(-1),
            Some(Some(Some(sheet))) => Some(sheet.raw().cast_signed()),
            // Its sheet was left out.
            Some(Some(None)) => continue,
            Some(None) => None,
        };
        let inserted = match read_name(name) {
            Reading::Derived => continue,
            Reading::Name(shown) if scope.is_some_and(|own| store.has_name(shown, own)) => continue,
            Reading::Name(shown) => scope.and_then(|own| insert(shown, own, name, store, links)),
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
    scope: i32,
    name: &DefinedName,
    store: &mut CellStore,
    links: &LinkedWorkbooks,
) -> Option<NameId> {
    let formula = &*name.formula;
    let notes = NameNotes {
        comment: name.comment.as_deref().and_then(ShortText::new),
        is_hidden: name.is_hidden,
    };
    let range = parse(formula).ok().and_then(|ast| fixed_range(&ast));
    if let Some(FixedRange { sheet, corners }) = range {
        let handle = store.sheet_called(&sheet);
        let id = handle.and_then(|on| {
            let sheet = on.raw();
            let target = NameTarget::Range { sheet, corners };
            insert_as(shown, scope, target, notes.clone(), store)
        });
        if id.is_some() {
            return id;
        }
    }

    let linked = links.spell(formula);
    if linked.has_unread_link {
        return None;
    }

    let text = &*linked.text;
    let spelled = formula_from_file(text, "");
    let source = format!("={}", spelled.as_deref().unwrap_or(text));
    insert_as(shown, scope, NameTarget::Formula(&source), notes, store)
}

/// Inserts one name; `None` when the workbook can't take it.
pub(super) fn insert_as(
    name: &str,
    scope: i32,
    target: NameTarget<'_>,
    notes: NameNotes,
    store: &mut CellStore,
) -> Option<NameId> {
    let input = NameInput {
        name,
        scope,
        target,
    };
    store.insert_name(&input, notes).ok()
}

/// A reference such as `Sheet1!$A$1:$B$2`.
pub(super) struct FixedRange {
    pub(super) sheet: String,
    /// The first row and column, then the last ones.
    pub(super) corners: [usize; 4],
}

pub(super) fn fixed_range(ast: &Ast) -> Option<FixedRange> {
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
        sheet: reference.sheet.name.clone(),
        corners: corners.map(usize_from_u32),
    })
}

fn is_fixed(flags: RangeFlags) -> bool {
    [flags.start, flags.end]
        .iter()
        .all(|corner| corner.with_quoted(false) == RefFlags::ABSOLUTE)
}
