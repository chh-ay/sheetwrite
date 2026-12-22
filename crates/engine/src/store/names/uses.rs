//! How formulas use defined names: the tree walks that find which formulas a
//! name change touches, which names a formula reads, and whether a name's
//! formula is one reference or reads differently from each cell.

use rustc_hash::FxHashSet;

use super::*;

/// Adds to `changed` every name whose formula uses a name in it, directly or
/// through other names. `positions` lists each formula after the names it
/// uses, so one pass finds them all unless names use each other.
pub(super) fn add_users(
    table: &NameTable,
    positions: &[FormulaPosition],
    changed: &mut Vec<String>,
) {
    let mut known: FxHashSet<String> = changed.iter().cloned().collect();
    loop {
        let before = changed.len();
        for &(index, place) in positions {
            let entry = &table.entries()[index];
            let (_, DefinedName::Formula(formula)) = &entry.definitions[place] else {
                continue;
            };
            let key = workbook_name_key(&entry.spelling);
            if known.contains(&key) {
                continue;
            }
            let mut uses = NameUses::default();
            used_names(&formula.ast, &mut uses);
            let is_changed = |name: &&str| known.contains(&workbook_name_key(name));
            if uses.names.iter().any(is_changed) {
                known.insert(key.clone());
                changed.push(key);
            }
        }
        if changed.len() == before {
            return;
        }
    }
}

/// How a formula uses the changed names.
pub(super) enum NameUse {
    None,
    /// It reads a changed name through its id: its reads and flags change.
    Read,
    /// Its tree binds differently: it calls a changed name or holds one
    /// unbound; it reads one that is a table's now; or it reads one and has a
    /// LET, whose tree is resolved in place.
    Bound,
}

/// The formulas of a sheet whose tree uses a defined name. A name change
/// scans every formula for them and usually finds few, so the scan has a
/// loop of its own, out of line; the `_family` suffix keeps wasm-opt from
/// inlining it back. Under JavaScriptCore, a list makes the scan of the
/// `name-define-unused` benchmark about 7% faster than a callback per user.
#[inline(never)]
pub(super) fn name_users_family(formulas: &SheetFormulas, slots: &FormulaStore) -> Vec<FormulaId> {
    formulas
        .ids()
        .filter(|&formula| slots.get(formula).is_some_and(FormulaEntry::uses_names))
        .collect()
}

/// The defined names that changed.
pub(super) struct ChangedNames<'a> {
    pub(super) ids: &'a [NameId],
    /// Those of `ids` that are a table's name now.
    pub(super) tables: &'a [NameId],
    /// Their folded names, for the names a formula holds unbound.
    pub(super) keys: &'a [String],
}

/// How `ast` uses the changed names.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node is walked through its children"
)]
pub(super) fn name_use(
    ast: &Ast,
    &ChangedNames { ids, tables, keys }: &ChangedNames<'_>,
    callable: &dyn Fn(NameId) -> bool,
) -> NameUse {
    let mut reads = false;
    let mut binds = false;
    let mut has_let = false;
    let mut visit = |node: &Ast| match node {
        Ast::DefinedName(id, _) => {
            reads |= ids.contains(id);
            binds |= tables.contains(id);
        }
        Ast::Name(name) => binds |= keys.contains(&workbook_name_key(name)),
        Ast::UnknownFunc(call) => {
            binds |= keys.contains(&workbook_name_key(&call.name))
                || matches!(call.args.first(), Some(Ast::DefinedName(id, _))
                    if ids.contains(id) && !callable(*id));
        }
        Ast::Func(crate::calc::Func::Let, ..) => has_let = true,
        _ => {}
    };
    walk(ast, &mut visit);
    if binds || (reads && has_let) {
        NameUse::Bound
    } else if reads {
        NameUse::Read
    } else {
        NameUse::None
    }
}

/// Calls `visit` on `ast` and on every node below it.
pub(super) fn walk(ast: &Ast, visit: &mut NodeVisit<'_>) {
    visit(ast);
    ast.any_child(&mut |child| {
        walk(child, visit);
        false
    });
}

/// Whether `ast` uses a defined name or calls a function that may be one.
pub(super) fn follows_names(ast: &Ast) -> bool {
    matches!(ast, Ast::DefinedName(..) | Ast::UnknownFunc(_))
        || ast.any_child(&mut |child| follows_names(child))
}

/// Whether `ast` holds a LAMBDA, whose body runs where it is called.
pub(super) fn holds_lambda(ast: &Ast) -> bool {
    matches!(ast, Ast::Lambda(_)) || ast.any_child(&mut |child| holds_lambda(child))
}

/// A name's formula that is one cell or range reference, read as a range
/// on `formula_sheet` with its relative axes moved by `shift`: an
/// unqualified reference reads that sheet. The caller keeps every moved
/// axis in the sheet.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node is not a single cell or range"
)]
pub(super) fn reference_target(
    ast: &Ast,
    formula_sheet: SheetHandle,
    shift: (u32, u32),
) -> Option<CellRange> {
    let cell = |sheet: SheetHandle, row: u32, column: u32, flags: RefFlags| {
        let (placed_row, placed_col) = shifted_cell(shift, row, column, flags);
        CellRange::new(sheet, placed_row, placed_col, placed_row, placed_col)
    };
    Some(match ast {
        Ast::Cell(row, column, flags) => cell(formula_sheet, *row, *column, *flags),
        Ast::AbsCell(sheet, row, column, flags) => cell(sheet.handle, *row, *column, *flags),
        Ast::Range(r0, c0, r1, c1, flags) => {
            shifted_range(shift, formula_sheet, (*r0, *c0), (*r1, *c1), *flags)
        }
        Ast::AbsRange(sheet, r0, c0, r1, c1, flags) => {
            shifted_range(shift, sheet.handle, (*r0, *c0), (*r1, *c1), *flags)
        }
        _ => return None,
    })
}

/// What [`used_names`] gathers: the names a formula uses, and the LET
/// variables in scope at the node it walks.
#[derive(Default)]
pub(super) struct NameUses<'a> {
    /// The names, in the order the walk meets them.
    pub(super) names: Vec<&'a str>,
    locals: Vec<&'a str>,
}

impl<'a> NameUses<'a> {
    /// Adds `name` unless a LET variable in scope has its spelling: inside
    /// its LET, a variable reads its own value whatever defined name is
    /// spelled the same, as in Excel.
    fn add(&mut self, name: &'a str) {
        if !self
            .locals
            .iter()
            .any(|local| local.eq_ignore_ascii_case(name))
        {
            self.names.push(name);
        }
    }
}

/// Adds to `uses` the names that `ast` uses, as a name or as a function it
/// calls. A name's formula keeps its LET variables as names, so a LET's
/// variables are in scope from the value after each one to the end of the
/// LET, as the binder scopes them.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node uses no name"
)]
pub(super) fn used_names<'a>(ast: &'a Ast, uses: &mut NameUses<'a>) {
    match ast {
        Ast::Name(name) => uses.add(name),
        Ast::UnknownFunc(call) => {
            uses.add(&call.name);
            for argument in &call.args {
                used_names(argument, uses);
            }
        }
        Ast::Func(crate::calc::Func::Let, arguments, _)
            if arguments.len() >= 3 && arguments.len() % 2 == 1 =>
        {
            let outer = uses.locals.len();
            // The guard leaves at least one binding pair before the body.
            let (bindings, body) = arguments.split_at(arguments.len() - 1);
            for [binding, value] in bindings.as_chunks::<2>().0 {
                used_names(value, uses);
                if let Ast::Name(local) = binding {
                    uses.locals.push(local);
                }
            }
            used_names(&body[0], uses);
            uses.locals.truncate(outer);
        }
        Ast::Func(_, arguments, _) => {
            for argument in arguments {
                used_names(argument, uses);
            }
        }
        Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => {
            used_names(left, uses);
            used_names(right, uses);
        }
        Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => used_names(inner, uses),
        Ast::Chain(chain, _) => {
            for operand in chain.operands() {
                used_names(operand, uses);
            }
        }
        Ast::LetSlot { expression, .. } => used_names(expression, uses),
        Ast::Lambda(definition) => used_names(&definition.body, uses),
        _ => {}
    }
}

/// Whether a name's formula reads differently from different cells: it has
/// a relative row or column, or a table reference, which can name the row
/// of the cell that uses it.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node reads the same from every cell"
)]
pub(super) fn is_positional(ast: &Ast) -> bool {
    match ast {
        Ast::Cell(_, _, flags) | Ast::AbsCell(_, _, _, flags) => {
            !flags.row_abs() || !flags.col_abs()
        }
        Ast::Range(.., flags) | Ast::AbsRange(.., flags) => [flags.start, flags.end]
            .iter()
            .any(|corner| !corner.row_abs() || !corner.col_abs()),
        Ast::SheetCell(reference) => !reference.flags.row_abs() || !reference.flags.col_abs(),
        Ast::SheetRange(reference) => [reference.flags.start, reference.flags.end]
            .iter()
            .any(|corner| !corner.row_abs() || !corner.col_abs()),
        Ast::SheetSpan(span) => [span.flags.start, span.flags.end]
            .iter()
            .any(|corner| !corner.row_abs() || !corner.col_abs()),
        Ast::UnresolvedStructured(_) | Ast::Structured(_) => true,
        Ast::Func(_, arguments, _) => arguments.iter().any(is_positional),
        Ast::UnknownFunc(call) => call.args.iter().any(is_positional),
        Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => {
            is_positional(left) || is_positional(right)
        }
        Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => is_positional(inner),
        Ast::Chain(chain, _) => chain.operands().any(is_positional),
        Ast::LetSlot { expression, .. } => is_positional(expression),
        Ast::Lambda(definition) => is_positional(&definition.body),
        _ => false,
    }
}
