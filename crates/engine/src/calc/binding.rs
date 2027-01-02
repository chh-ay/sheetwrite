//! Binding parsed names to sheets, spans, defined names and tables.

use sheetwrite_base::same_local_name;

use super::*;

/// Bind the detached sheet references of a tree to sheet handles: a
/// sheet-qualified cell or range whose sheet `resolve` finds gets its
/// handle, and so does each endpoint of a 3-D reference. `place_span` gives
/// a 3-D reference with both endpoints bound the sheets it spans, and fails
/// when an endpoint is not in the tab order. A sheet that `resolve` does not
/// find stays detached. Returns whether any reference changed.
pub(crate) fn bind_sheet_refs(
    ast: &mut Ast,
    resolve: &SheetResolver<'_>,
    place_span: &SpanPlacer<'_>,
) -> bool {
    // Every node other than a sheet reference binds through its children. A
    // defined name's formula binds its sheets when it is defined.
    if let Ast::Detached(reference) = ast {
        let Some(bound) =
            resolve(&reference.sheet.name).and_then(|handle| bound_target(reference, handle))
        else {
            return false;
        };
        *ast = bound;
        return true;
    }
    if let Ast::SheetSpan(span) = ast {
        let mut changed = false;
        for endpoint in [&mut span.first, &mut span.last] {
            if let Some(handle) = endpoint.name.as_deref().and_then(resolve) {
                endpoint.handle = handle;
                endpoint.name = None;
                changed = true;
            }
        }
        if !span.first.handle.is_none() && !span.last.handle.is_none() {
            changed |= place_span(span);
        }
        return changed;
    }
    ast.fold_children_mut(&mut |child| bind_sheet_refs(child, resolve, place_span))
}

/// The cell or range of `reference` on the sheet with `handle`; `None` for a
/// name, which only the name table binds (`CellStore::bind_formula_names`).
pub(super) const fn bound_target(reference: &DetachedRef, handle: SheetHandle) -> Option<Ast> {
    let sheet = SheetRef { handle };
    if let Ast::Cell(row, column, flags) = reference.target {
        return Some(Ast::AbsCell(sheet, row, column, flags));
    }
    if let Ast::Range(r0, c0, r1, c1, flags) = reference.target {
        return Some(Ast::AbsRange(sheet, r0, c0, r1, c1, flags));
    }

    None
}

/// Whether `ast` refers to a sheet that this workbook misses.
pub(crate) fn has_unresolved_local_sheets(ast: &Ast) -> bool {
    misses_sheet(ast, &|_| true)
}

/// Whether `ast` reads cells of a sheet that this workbook misses, which a
/// defined name can't; it can use a name there, and waits for the sheet.
pub(crate) fn has_unresolved_local_cells(ast: &Ast) -> bool {
    misses_sheet(ast, &|reference| !matches!(reference.target, Ast::Name(_)))
}

/// Which references to a missing sheet count.
type Counts<'a> = dyn Fn(&DetachedRef) -> bool + 'a;

fn misses_sheet(ast: &Ast, counts: &Counts<'_>) -> bool {
    if let Ast::Detached(reference) = ast {
        return !is_external_sheet(&reference.sheet.name) && counts(reference);
    }
    if let Ast::SheetSpan(span) = ast {
        return span.first.name.is_some() || span.last.name.is_some();
    }
    ast.any_child(&mut |child| misses_sheet(child, counts))
}

/// Adds the keys of the sheets that `ast` waits for, for a cell, a range, a 3-D
/// reference or a name.
pub(crate) fn unresolved_sheet_names(ast: &Ast, out: &mut Vec<SheetNameKey>) {
    if let Ast::Detached(reference) = ast {
        out.push(sheet_name_key(&reference.sheet.name));
    } else if let Ast::SheetSpan(span) = ast {
        for endpoint in [&span.first, &span.last] {
            if let Some(name) = endpoint.name.as_deref() {
                out.push(sheet_name_key(name));
            }
        }
    } else {
        ast.any_child(&mut |child| {
            unresolved_sheet_names(child, out);
            false
        });
    }
}

fn tab_position(order: &[SheetHandle], handle: SheetHandle) -> Option<usize> {
    order.iter().position(|&tab| tab == handle)
}

/// Gives a span with resolved endpoints the sheets between them in tab
/// order. Endpoints written in reverse tab order are swapped, so `first` is
/// always the earlier tab. Fails when an endpoint is not in `order`.
pub(crate) fn place_span(span: &mut SheetSpanRef, order: &[SheetHandle]) -> bool {
    let (Some(mut start), Some(mut end)) = (
        tab_position(order, span.first.handle),
        tab_position(order, span.last.handle),
    ) else {
        return false;
    };
    if start > end {
        std::mem::swap(&mut span.first, &mut span.last);
        std::mem::swap(&mut start, &mut end);
    }

    span.sheets.clear();
    span.sheets.extend_from_slice(&order[start..=end]);
    true
}

/// Whether the formula's own tree holds a 3-D reference; a defined name's
/// spans belong to the name, which `refresh_sheet_spans` does not rewrite.
pub(crate) fn ast_contains_sheet_span(ast: &Ast) -> bool {
    matches!(ast, Ast::SheetSpan(_)) || ast.any_child(&mut ast_contains_sheet_span)
}

/// Re-places every 3-D reference in `ast` after tabs were moved, inserted or
/// removed, as Excel does: removed sheets leave the span, a removed endpoint
/// gives way to its nearest surviving neighbour inside the span, and an
/// endpoint moved past the other endpoint leaves the span, so its inner
/// neighbour becomes the endpoint. A span with one sheet left becomes a plain
/// reference to it, and one without any `#REF!`. `names` holds the sheet name of
/// each handle.
pub(crate) fn refresh_sheet_spans(ast: &mut Ast, order: &[SheetHandle], names: &[String]) -> bool {
    match ast {
        Ast::SheetSpan(span) => {
            let Some(changed) = refresh_span(span, order, names) else {
                *ast = Ast::InvalidRef;
                return true;
            };
            if changed && span.first.handle == span.last.handle {
                *ast = on_its_only_sheet(span);
            }
            changed
        }
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Name(_)
        | Ast::DefinedName(..)
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::Cell(..)
        | Ast::Detached(_)
        | Ast::AbsCell(..)
        | Ast::Range(..)
        | Ast::AbsRange(..)
        | Ast::InvalidRef
        | Ast::Func(..)
        | Ast::UnknownFunc(..)
        | Ast::Bin(..)
        | Ast::Cmp(..)
        | Ast::Neg(..)
        | Ast::Pos(..)
        | Ast::Percent(..)
        | Ast::Chain(..)
        | Ast::LetSlot { .. }
        | Ast::LetName { .. }
        | Ast::Array { .. } => {
            ast.fold_children_mut(&mut |child| refresh_sheet_spans(child, order, names))
        }
        Ast::Parameter { .. } | Ast::Lambda(_) | Ast::RegexPattern(_) => {
            ast.fold_children_mut(&mut |child| refresh_sheet_spans(child, order, names))
        }
    }
}

const fn on_its_only_sheet(span: &SheetSpanRef) -> Ast {
    let sheet = SheetRef {
        handle: span.first.handle,
    };
    let flags = RangeFlags {
        start: span.flags.start.with_quoted(span.first.quoted),
        end: span.flags.end,
    };

    if span.cell {
        Ast::AbsCell(sheet, span.row_start, span.col_start, flags.start)
    } else {
        Ast::AbsRange(
            sheet,
            span.row_start,
            span.col_start,
            span.row_end,
            span.col_end,
            flags,
        )
    }
}

/// Whether `span` changed, or `None` when none of its sheets is left.
fn refresh_span(span: &mut SheetSpanRef, order: &[SheetHandle], names: &[String]) -> Option<bool> {
    let survivors: Vec<(SheetHandle, usize)> = span
        .sheets
        .iter()
        .filter_map(|&handle| tab_position(order, handle).map(|position| (handle, position)))
        .collect();
    let mut low = 0;
    let mut high = survivors.len().checked_sub(1)?;

    // Only one tab moves at a time, so the endpoint that now sits beyond its
    // own inner neighbour is the one that moved.
    while survivors[low].1 > survivors[high].1 {
        if survivors[low].1 > survivors[low + 1].1 {
            low += 1;
        } else {
            high -= 1;
        }
    }

    let (first, start) = survivors[low];
    let (last, end) = survivors[high];
    let sheets = &order[start..=end];
    if first == span.first.handle && last == span.last.handle && span.sheets == sheets {
        return Some(false);
    }

    for (endpoint, handle) in [(&mut span.first, first), (&mut span.last, last)] {
        if endpoint.handle != handle {
            let name = names.get(handle.index()).map_or("", String::as_str);
            endpoint.handle = handle;
            endpoint.name = None;
            endpoint.quoted = sheet_name_needs_quotes(name);
        }
    }
    span.sheets.clear();
    span.sheets.extend_from_slice(sheets);
    Some(true)
}

/// A name as a formula writes it.
#[derive(Clone, Copy)]
pub(crate) struct WrittenName<'a> {
    pub(crate) name: &'a str,
    /// The reference that holds it when a sheet qualifies it (`Sheet2!Rate`).
    pub(crate) on_sheet: Option<&'a DetachedRef>,
    /// Whether the formula calls it (`MYFN(A1)`).
    pub(crate) is_called: bool,
}

/// Gives a name of a formula what it binds to. `None` leaves it as written.
pub(crate) type NameBinder<'a> = dyn FnMut(WrittenName<'_>) -> Option<Ast> + 'a;

/// Needs sheet references with stable handles. A LET or LAMBDA name shadows a
/// defined name in its scope and stays as written.
pub(crate) fn bind_defined_names(mut ast: Ast, resolve: &mut NameBinder<'_>) -> Ast {
    bind_names_in(&mut ast, resolve, &mut Vec::new());
    ast
}

/// The names that LET and LAMBDA declare, without those that also stand for a defined name.
pub(crate) fn names_used_only_locally(ast: Ast) -> Vec<String> {
    let mut declared = Vec::new();
    collect_declared_names(&ast, &mut declared);

    if !declared.is_empty() {
        bind_defined_names(ast, &mut |written| {
            // Behind a sheet it is never the declared one, so the two can't be mixed up.
            if written.on_sheet.is_none() {
                declared.retain(|name| !same_local_name(name, written.name));
            }
            None
        });
    }
    declared
}

fn collect_declared_names(ast: &Ast, found: &mut Vec<String>) {
    if let Ast::Func(function, arguments, _) = ast {
        let is_lambda = matches!(function, Func::Analysis(crate::eval::analysis::LAMBDA_ID));
        // In LET a value follows each name.
        let distance = if *function == Func::Let {
            Some(2)
        } else {
            is_lambda.then_some(1)
        };
        if let (Some(step), Some((_result, declaring))) = (distance, arguments.split_last()) {
            let names = declaring.iter().step_by(step);
            found.extend(names.filter_map(Ast::declared_parameter).map(str::to_owned));
        }
    }

    ast.any_child(&mut |child| {
        collect_declared_names(child, found);
        false
    });
}

fn is_local(locals: &[Box<str>], name: &str) -> bool {
    locals.iter().any(|local| same_local_name(local, name))
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node binds through its children"
)]
fn bind_names_in(ast: &mut Ast, resolve: &mut NameBinder<'_>, locals: &mut Vec<Box<str>>) {
    match ast {
        Ast::Name(name) => {
            if !is_local(locals, name) {
                let written = WrittenName {
                    name,
                    on_sheet: None,
                    is_called: false,
                };
                if let Some(bound) = resolve(written) {
                    *ast = bound;
                }
            }
        }
        Ast::Detached(reference) => {
            if let Ast::Name(name) = &reference.target {
                let written = WrittenName {
                    name,
                    on_sheet: Some(reference),
                    is_called: false,
                };
                if let Some(bound) = resolve(written) {
                    *ast = bound;
                }
            }
        }
        Ast::Func(Func::Let, arguments, _) if arguments.len() >= 3 && arguments.len() % 2 == 1 => {
            let outer = locals.len();
            let last = arguments.len() - 1;
            for index in (1..last).step_by(2) {
                bind_names_in(&mut arguments[index], resolve, locals);
                if let Ast::Name(name) = &arguments[index - 1] {
                    locals.push(name.clone());
                }
            }
            bind_names_in(&mut arguments[last], resolve, locals);
            locals.truncate(outer);
        }
        Ast::Func(Func::Analysis(crate::eval::analysis::LAMBDA_ID), arguments, _) => {
            let outer = locals.len();
            if let Some((body, parameters)) = arguments.split_last_mut() {
                for name in parameters.iter().filter_map(Ast::declared_parameter) {
                    locals.push(name.into());
                }
                bind_names_in(body, resolve, locals);
            }
            locals.truncate(outer);
        }
        Ast::UnknownFunc(call) => {
            for argument in &mut call.args {
                bind_names_in(argument, resolve, locals);
            }
            // `MYFN(A1)` calls the LAMBDA that the defined name MYFN holds.
            if !is_local(locals, &call.name) {
                let written = WrittenName {
                    name: &call.name,
                    on_sheet: None,
                    is_called: true,
                };
                if let Some(callee) = resolve(written) {
                    let arguments = std::mem::take(&mut call.args);
                    *ast = named_lambda_call(callee, arguments);
                }
            }
        }
        _ => {
            ast.fold_children_mut(&mut |child| {
                bind_names_in(child, resolve, locals);
                false
            });
        }
    }
}

/// A call of the LAMBDA that a defined name holds, in the form an immediate
/// `LAMBDA(…)(…)` call parses to: the function, then the arguments.
pub(crate) fn named_lambda_call(callee: Ast, arguments: Box<[Ast]>) -> Ast {
    let mut call = Vec::with_capacity(arguments.len() + 1);
    call.push(callee);
    call.extend(arguments);
    Ast::UnknownFunc(Box::new(UnknownCall {
        name: LAMBDA_CALL.into(),
        args: call.into(),
    }))
}

/// Resolves the table references in `ast` in place, for a formula in the
/// cell at (`formula_row`, `formula_col`) of `formula_sheet`. A reference
/// that `resolve` cannot place stays unresolved. Returns whether any
/// reference was bound.
pub(crate) fn resolve_structured_refs<F>(
    ast: &mut Ast,
    formula_sheet: SheetHandle,
    formula_row: u32,
    formula_col: u32,
    resolve: &F,
) -> bool
where
    F: Fn(&WrittenTableRef<'_>, SheetHandle, u32, u32) -> Option<StructuredRef> + ?Sized,
{
    // Every other node holds table references only through its children.
    if let Ast::UnresolvedStructured(reference) = ast {
        let Some(resolved) = resolve(reference, formula_sheet, formula_row, formula_col) else {
            return false;
        };
        *ast = Ast::Structured(resolved);
        return true;
    }
    ast.fold_children_mut(&mut |child| {
        resolve_structured_refs(child, formula_sheet, formula_row, formula_col, resolve)
    })
}
