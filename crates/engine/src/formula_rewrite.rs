//! Reference rewrites that replace only the text of references, so a
//! formula keeps the spacing, case and parentheses that its author wrote, as
//! Excel keeps them. Pasted and filled cells and conditional-format rules are
//! rewritten from their text alone; formulas and defined names in the store
//! are rewritten through their parse tree, and their references are then
//! written again from the tree. Each reference follows the rules of formulas
//! in the store (whole columns and rows, the `XFD1048576` sheet edge, `#REF!`
//! for a reference that leaves the sheet).

use std::borrow::Cow;

use crate::calc::{
    area, bind_defined_names, lex_token, parse, parse_a1, refresh_table_refs, rename_tables_in,
    resolve_structured_refs, sheet_name_key, sheet_name_needs_quotes, translate_relative_refs,
    write_ast, write_ast_with_names, write_sheet_name, AreaEnd, AreaRef, Ast, CellRef, Func,
    NameAfter, NewColumnName, NewTableName, NodeVisit, StructuredRef, TableBinder, Tok,
    WrittenNames, WrittenTableRef, LAMBDA_CALL,
};
use crate::cell_area::{area_at, area_between};
use crate::cell_move::{shifted_cells, CellMove, Fate};
use crate::sheet_handle::SheetHandle;
use crate::store::names::NameTable;
use crate::types::FormulaError;
use sheetwrite_base::{
    same_local_name, same_name, Axis, Carried, Cut, LineMove, LineShift, Lines, Shift,
};

#[must_use]
pub fn translate_formula(source: &str, row_delta: i32, col_delta: i32) -> String {
    rewrite_references(source, &mut |reference, _| {
        translate_relative_refs(reference, i64::from(row_delta), i64::from(col_delta));
        WrittenSheet::AsBefore
    })
}

/// Adjust a formula whose row a sort moves by `row_delta`, as Excel does: the
/// relative row parts of references without a sheet name move with the row,
/// so a reference to the same row stays on that row. Absolute parts, columns
/// and references with a sheet name, also of the formula's own sheet, stay.
pub(crate) fn sort_formula(source: &str, row_delta: i32) -> String {
    rewrite_references(source, &mut |reference, on_sheet| {
        if on_sheet == OnSheet::OfFormula {
            translate_relative_refs(reference, i64::from(row_delta), 0);
        }

        WrittenSheet::AsBefore
    })
}

#[must_use]
pub fn range_after_cell_move(range: &[u32], block: &[u32], shift: bool) -> Option<Vec<u32>> {
    let (
        &[sheet, first_row, first_col, last_row, last_col],
        &[row, column, rows, columns, to_sheet, to_row, to_col],
    ) = (range, block)
    else {
        return None;
    };
    let edit = CellMove::new(
        SheetHandle::from_raw(0),
        area_at((row, column), (rows, columns))?,
        SheetHandle::from_raw(to_sheet),
        area_at((to_row, to_col), (1, 1))?.first(),
        shift,
    )?;
    let area = area_between((first_row, first_col), (last_row, last_col))?;
    match edit.fate(SheetHandle::from_raw(sheet), area) {
        Fate::Kept => None,
        Fate::Lost => Some(Vec::new()),
        Fate::Moved(after_sheet, after) => Some(vec![
            after_sheet.raw(),
            after.first().row.index(),
            after.first().col.index(),
            after.last().row.index(),
            after.last().col.index(),
        ]),
    }
}

#[must_use]
pub fn formula_after_edit(
    source: &str,
    edited_sheet: &str,
    on_edited_sheet: bool,
    edits: &[u32],
) -> String {
    shifts_from(edits).map_or_else(
        || source.to_owned(),
        |shifts| formula_after_shifts(source, edited_sheet, on_edited_sheet, &shifts),
    )
}

/// [`formula_after_edit`] for edits that are read already.
pub(crate) fn formula_after_shifts(
    source: &str,
    edited_sheet: &str,
    on_edited_sheet: bool,
    shifts: &[Shift],
) -> String {
    let edited_key = sheet_name_key(edited_sheet);

    rewrite_references(source, &mut |reference, on_sheet| {
        let follows = match on_sheet {
            OnSheet::OfFormula => on_edited_sheet,
            OnSheet::Named(name) => sheet_name_key(name) == edited_key,
            OnSheet::Elsewhere => false,
        };

        if follows {
            for &shift in shifts {
                follow_shift(reference, shift);
            }
        }

        WrittenSheet::AsBefore
    })
}

/// The edits of rows and columns that [`formula_after_edit`] gets as numbers.
/// `None` when one of them can't exist, or edits only a part of the lines.
#[must_use]
pub fn line_edits(edits: &[u32]) -> Option<Vec<LineShift>> {
    let shifts = shifts_from(edits)?.into_iter();
    let lines = shifts.map(|shift| match shift {
        Shift::Lines(edit) => Some(edit),
        Shift::Part(_) | Shift::Cut(_) => None,
    });
    lines.collect()
}

/// The edits that [`formula_after_edit`] gets as numbers; `None` when one of
/// them can't exist.
fn shifts_from(mut numbers: &[u32]) -> Option<Vec<Shift>> {
    let mut shifts = Vec::new();

    while let Some(kind) = numbers.first() {
        let length = match kind {
            0 | 1 | 3 | 4 => 3,
            2 | 5 => 4,
            _ => 7,
        };
        let (edit, rest) = numbers.split_at_checked(length)?;
        shifts.push(shift_from(edit)?);
        numbers = rest;
    }

    Some(shifts)
}

/// One edit of [`shifts_from`]; `None` for lines or cells that can't exist.
pub(crate) fn shift_from(edit: &[u32]) -> Option<Shift> {
    match *edit {
        [kind @ 0..=5, first, count, ref landing @ ..] => {
            let axis = if kind < 3 { Axis::Row } else { Axis::Column };

            let lines = Lines::new(axis, first, count)?;
            let shift = match (kind % 3, landing) {
                (0, []) => LineShift::Insert(lines),
                (1, []) => LineShift::Remove(lines),
                (2, &[to]) => LineShift::Move(LineMove::new(lines, to)?),
                _ => return None,
            };

            Some(Shift::Lines(shift))
        }
        [kind @ 6..=7, row, column, rows, columns, to_row, to_column] => {
            let source = area_at((row, column), (rows, columns))?;
            let landing = area_at((to_row, to_column), (rows, columns))?.first();

            if kind == 7 {
                shifted_cells(source, landing)
            } else {
                Cut::new(source, landing).map(Shift::Cut)
            }
        }
        _ => None,
    }
}

/// Follows `shift` in a cell or range, also inside `A1#`.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node is walked through its children"
)]
fn follow_shift(node: &mut Ast, shift: Shift) -> bool {
    let area = match node {
        Ast::Cell(row, column, _) => area_between((*row, *column), (*row, *column)),
        Ast::Range(r0, c0, r1, c1, _) => area_between((*r0, *c0), (*r1, *c1)),
        _ => return node.fold_children_mut(&mut |child| follow_shift(child, shift)),
    };

    let after = match area.map(|before| shift.carry(before)) {
        None | Some(Carried::Same) => return false,
        Some(Carried::Gone) => {
            *node = Ast::InvalidRef;
            return true;
        }
        Some(Carried::At(after)) => after,
    };

    let (first, last) = (after.first(), after.last());

    match node {
        Ast::Cell(row, column, _) => (*row, *column) = (first.row.index(), first.col.index()),
        Ast::Range(r0, c0, r1, c1, _) => {
            (*r0, *c0) = (first.row.index(), first.col.index());
            (*r1, *c1) = (last.row.index(), last.col.index());
        }
        _ => return false,
    }

    true
}

/// Each column of `table` in `before` gets the name at the same place in `after`, all at
/// once, so two can trade their names. An empty one in `before` is the table itself, and an
/// empty `table` is the one around the formula, whose name brackets can leave out.
#[must_use]
pub fn rename_structured_reference(
    source: &str,
    table: &str,
    before: &[String],
    after: &[String],
) -> String {
    let name_after = |name: &str| {
        let mut names = before.iter().zip(after);
        let (_, now) = names.find(|(old, _)| same_name(old, name))?;
        Some(NameAfter::Called(now))
    };
    let table_after = name_after("");
    let new_column = |owner: &str, name: &str| {
        let is_its_column = !name.is_empty() && same_name(owner, table);
        is_its_column.then(|| name_after(name)).flatten()
    };

    rename_tables(
        source,
        &|name| table_after.filter(|_| same_name(name, table)),
        &new_column,
    )
}

/// A formula that can't be read stays as it is.
pub(crate) fn rename_tables(
    source: &str,
    new_table: &NewTableName<'_, '_>,
    new_column: &NewColumnName<'_, '_>,
) -> String {
    let Ok(mut ast) = parse(source) else {
        return source.to_owned();
    };
    if !rename_tables_in(&mut ast, new_table, new_column) {
        return source.to_owned();
    }

    let as_written = WrittenNames {
        sheets: &[],
        tables: None,
        names: None,
    };
    write_references_as(source, &ast, &as_written, Spelling::Typed)
}

/// References to these tables, which are gone from the workbook, become plain ones. For a
/// formula of an object, which isn't in the row of a table. `bind` still knows the tables.
pub(crate) fn tables_to_cells(
    source: &str,
    gone: &[u16],
    bind: &TableBinder<'_>,
    sheet_names: &[String],
) -> String {
    let Ok(parsed) = parse(source) else {
        return source.to_owned();
    };

    let bound_if_gone = |written: &WrittenTableRef<'_>| {
        written.table.as_ref()?;
        let reference = bind(written)?;
        gone.contains(&reference.table).then_some(reference)
    };

    // A table's name alone reads as any other name, which LET or LAMBDA can declare.
    let mut is_changed = false;
    let mut ast = bind_defined_names(parsed, &mut |used| {
        if used.is_called || used.on_sheet.is_some() {
            return None;
        }
        let whole = bound_if_gone(&WrittenTableRef::whole(Cow::Borrowed(used.name)))?;
        is_changed = true;
        Some(whole.as_plain())
    });
    is_changed |=
        resolve_structured_refs(&mut ast, SheetHandle::NONE, 0, 0, &|written, _, _, _| {
            bound_if_gone(written)
        });
    if !is_changed {
        return source.to_owned();
    }

    for table in gone {
        refresh_table_refs(&mut ast, *table, &StructuredRef::as_plain);
    }

    let as_written = WrittenNames {
        sheets: sheet_names,
        tables: None,
        names: None,
    };
    write_references_as(source, &ast, &as_written, Spelling::Typed)
}

pub(crate) fn rename_columns(source: &str, new_name: &NewColumnName<'_, '_>) -> String {
    rename_tables(source, &|_| None, new_name)
}

#[must_use]
pub fn rename_formula_sheet(source: &str, from: &str, to: &str) -> String {
    let Some(lexemes) = lex(source) else {
        return source.to_owned();
    };

    let renamed = sheet_name_key(from);
    let mut out = String::with_capacity(source.len());
    let mut copied = 0;

    for reference in references(&lexemes) {
        let first = lexemes.partition_point(|lexeme| lexeme.start < reference.start);
        let Some(length) = lexemes[first..]
            .iter()
            .take_while(|lexeme| lexeme.end <= reference.end)
            .position(|lexeme| matches!(lexeme.tok, Tok::Bang))
        else {
            continue;
        };
        let bang = &lexemes[first + length];

        // Quotes stand around both ends of a span or around one of them.
        let sheets: String = lexemes[first..first + length]
            .iter()
            .map(|lexeme| {
                if let Tok::Ident(name, _) = &lexeme.tok {
                    name.as_ref()
                } else {
                    &source[lexeme.start..lexeme.end]
                }
            })
            .collect();
        if sheets.contains('[')
            || !sheets
                .split(':')
                .any(|sheet| sheet_name_key(sheet) == renamed)
        {
            continue;
        }

        let names: Vec<&str> = sheets
            .split(':')
            .map(|sheet| {
                if sheet_name_key(sheet) == renamed {
                    to
                } else {
                    sheet
                }
            })
            .collect();
        let quoted = names.iter().any(|name| sheet_name_needs_quotes(name));

        out.push_str(&source[copied..reference.start]);
        write_sheet_name(&names.join(":"), quoted, &mut out);
        copied = bang.start;
    }

    out.push_str(&source[copied..]);
    out
}

#[must_use]
pub fn remove_formula_sheet(source: &str, sheet: &str) -> String {
    let Some(lexemes) = lex(source) else {
        return source.to_owned();
    };
    let deleted = sheet_name_key(sheet);

    let mut out = String::with_capacity(source.len());
    let mut copied = 0;
    for reference in references(&lexemes) {
        if matches!(sheet_of(&reference, &lexemes), OnSheet::Named(name) if sheet_name_key(name) == deleted)
        {
            out.push_str(&source[copied..reference.start]);
            out.push_str(FormulaError::Ref.shown_text());
            copied = reference.end;
        }
    }

    out.push_str(&source[copied..]);
    out
}

/// Tokens past half the source length that the first token buffer holds.
const TOKEN_SLACK: usize = 4;

/// Tokens per reference in a typical formula, for the first reference buffer:
/// a reference and the operator or separator around it.
const TOKENS_PER_REFERENCE: usize = 4;

/// One token of the source and its byte span.
struct Lexeme<'a> {
    tok: Tok<'a>,
    start: usize,
    end: usize,
}

/// One reference in the source text, as the parser reads it: a cell, range
/// or 3-D reference, a table reference, `#REF!`, or a name.
struct Reference {
    /// The cell, spill (`A1#`) or range of a cell, range or 3-D reference,
    /// without its sheet qualifier. A table reference, `#REF!` and a name
    /// have none.
    ast: Option<Ast>,
    qualified: bool,
    /// Set for a name, which only [`write_references`] pairs with a node.
    name: Option<NameText>,
    /// Byte offset of the reference, with its sheet or workbook qualifier.
    start: usize,
    /// Byte offset of the coordinates, or of a qualified name after its `!`.
    coordinates_start: usize,
    end: usize,
}

/// How a name stands in formula text.
#[derive(Clone, Copy, PartialEq)]
enum NameText {
    /// After a sheet or a workbook: `Sheet2!Rate`, `Budget.xlsx!Total`.
    Qualified,
    /// Alone: a defined name, a table's name or a LET or LAMBDA name.
    Bare,
}

impl Reference {
    /// A table reference or `#REF!` from lexeme `first` to lexeme `last`.
    const fn whole(lexemes: &[Lexeme<'_>], first: usize, last: usize) -> Self {
        Self {
            ast: None,
            qualified: false,
            name: None,
            start: lexemes[first].start,
            coordinates_start: lexemes[first].start,
            end: lexemes[last].end,
        }
    }

    /// A qualified name from lexeme `first` to the name at lexeme `last`.
    fn name(lexemes: &[Lexeme<'_>], first: usize, last: usize) -> Self {
        Self {
            name: Some(NameText::Qualified),
            coordinates_start: lexemes[last].start,
            ..Self::whole(lexemes, first, last)
        }
    }

    /// Whether the reference, as `source` spells it, reads the same as
    /// `node`, which is `written` in Excel's spelling.
    fn names_same_cells(&self, node: &Ast, source: &str, written: &str) -> bool {
        let Some(ast) = &self.ast else {
            return same_name(&source[self.start..self.end], written);
        };
        // The usual reference that an edit moved needs no text to tell.
        if let (Some(typed), Some(current)) = (corners(ast), corners(node)) {
            if typed != current {
                return false;
            }
        }
        let mut coordinates = String::new();
        write_ast(ast, &mut coordinates);
        written
            .strip_suffix(coordinates.as_str())
            .is_some_and(|qualifier| {
                same_name(qualifier, &source[self.start..self.coordinates_start])
            })
    }

    /// Whether the text ends with the spill suffix `#`.
    const fn spills(&self) -> bool {
        matches!(self.ast, Some(Ast::Func(Func::AnchorArray, ..)))
    }
}

/// The first and last row and column of a cell or range reference.
const fn corners(ast: &Ast) -> Option<[u32; 4]> {
    if let Ast::Cell(row, column, _) | Ast::AbsCell(_, row, column, _) = ast {
        return Some([*row, *column, *row, *column]);
    }

    if let Ast::Range(r0, c0, r1, c1, _) | Ast::AbsRange(_, r0, c0, r1, c1, _) = ast {
        return Some([*r0, *c0, *r1, *c1]);
    }

    None
}

/// The sheet that a reference in a formula's text is on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum OnSheet<'a> {
    /// No sheet is written: the sheet of the formula.
    OfFormula,
    Named(&'a str),
    /// A span of sheets, or a sheet of another workbook.
    Elsewhere,
}

fn sheet_of<'a>(reference: &Reference, lexemes: &'a [Lexeme<'_>]) -> OnSheet<'a> {
    if !reference.qualified && reference.name.is_none() {
        return OnSheet::OfFormula;
    }

    // One sheet is written as its name and a `!`.
    let first = lexemes.partition_point(|lexeme| lexeme.start < reference.start);
    match lexemes.get(first..first + 2) {
        Some(
            [Lexeme {
                tok: Tok::Ident(name, _),
                ..
            }, Lexeme { tok: Tok::Bang, .. }],
        ) => OnSheet::Named(name),
        _ => OnSheet::Elsewhere,
    }
}

/// The sheet name that a rewritten reference gets.
pub(crate) enum WrittenSheet {
    AsBefore,
    /// None: the sheet of the formula.
    OfFormula,
    Named(String),
}

/// What a caller of [`rewrite_references`] does to one reference. `dyn`, so one
/// copy of the function serves every caller.
type ReferenceRewrite<'a> = dyn FnMut(&mut Ast, OnSheet<'_>) -> WrittenSheet + 'a;

/// Rewrite each reference through `rewrite` and replace the text of the
/// ones that change. A source that does not lex is not a formula the engine
/// accepts, so it is returned unchanged.
pub(crate) fn rewrite_references(source: &str, rewrite: &mut ReferenceRewrite<'_>) -> String {
    let Some(lexemes) = lex(source) else {
        return source.to_owned();
    };

    let mut out = String::with_capacity(source.len());
    let mut copied = 0;
    for reference in references(&lexemes) {
        let Some(original) = &reference.ast else {
            continue;
        };
        let mut rewritten = original.clone();
        let sheet = rewrite(&mut rewritten, sheet_of(&reference, &lexemes));
        if rewritten == *original && matches!(sheet, WrittenSheet::AsBefore) {
            continue;
        }

        // A deleted reference loses its sheet name and spill suffix too:
        // `Sheet2!A1#` becomes `#REF!`, which is how the engine writes it.
        let is_gone = is_deleted(&rewritten);
        let replaced_from = if is_gone || !matches!(sheet, WrittenSheet::AsBefore) {
            reference.start
        } else {
            reference.coordinates_start
        };
        out.push_str(&source[copied..replaced_from]);
        if is_gone {
            rewritten = Ast::InvalidRef;
        }

        if let (false, WrittenSheet::Named(name)) = (is_gone, &sheet) {
            write_sheet_name(name, sheet_name_needs_quotes(name), &mut out);
            out.push('!');
        }

        write_ast(&rewritten, &mut out);
        copied = reference.end;
    }

    out.push_str(&source[copied..]);
    out
}

/// `source` with each reference written again from `ast`, its parse after a
/// rewrite of the references. A reference is a cell, range, 3-D or table
/// reference, or `#REF!`. Only a reference that names other cells than the
/// tree does is replaced, in Excel's spelling; the rest stays as written,
/// `a1` for `A1` included. So a formula whose references an edit moved and
/// the edit back returned reads as it was typed.
///
/// The references of the tree and of the text are paired in source order.
/// When the counts differ, they cannot be paired, and the whole formula is
/// written from the tree. Out of line: every reader of formula text calls it.
#[inline(never)]
pub(crate) fn write_references(source: &str, ast: &Ast, names: &WrittenNames<'_>) -> String {
    write_references_as(source, ast, names, Spelling::Typed)
}

/// Writes the name of the qualified name at `start` of `out` as `typed`, when
/// it is the same: a sheet's new name changes only the part before the `!`.
fn keep_typed_name(out: &mut String, start: usize, typed: &str) {
    let Some(bang) = out[start..].rfind('!') else {
        return;
    };
    let name = start + bang + 1;

    if same_name(&out[name..], typed) {
        out.truncate(name);
        out.push_str(typed);
    }
}

/// How [`write_references_as`] writes a reference whose text names the same
/// cells as the tree in another spelling, as `data!a1` does for `Data!A1`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Spelling {
    Typed,
    /// As the workbook spells its names now: a rename that changes only the
    /// case of a name shows in the formulas that use it.
    Current,
}

pub(crate) fn write_references_as(
    source: &str,
    ast: &Ast,
    names: &WrittenNames<'_>,
    spelling: Spelling,
) -> String {
    // A qualified name pairs with its node when the name table tells the
    // bound ones apart, or when the tree holds none bound; else names stay
    // as written and only references pair.
    let mut pairing = NamePairing {
        qualified: names.names.is_some() || !has_defined_name(ast),
        bare: false,
        table: names.names,
    };
    let mut spans: Vec<Reference> =
        lex(source).map_or_else(Vec::new, |lexemes| references(&lexemes));
    // A table's name alone is a reference in the tree, `#REF!` once the table
    // is gone, but a plain name in the text. Then the plain names of both are
    // paired too.
    let mut nodes = 0;
    for_each_reference(ast, pairing, &mut |_| nodes += 1);
    pairing.bare = nodes != spans.iter().filter(|span| pairing.takes_text(span)).count();
    spans.retain(|span| pairing.takes_text(span));
    let mut out = String::with_capacity(source.len());
    let mut copied = 0;
    let mut count = 0;
    for_each_reference(ast, pairing, &mut |node| {
        let Some(span) = spans.get(count) else {
            count += 1;
            return;
        };
        count += 1;
        if pairing.stays_as_written(node) {
            return;
        }
        // The usual reference that no edit moved.
        if spelling == Spelling::Typed && !span.qualified && span.ast.as_ref() == Some(node) {
            return;
        }
        let kept = out.len();
        out.push_str(&source[copied..span.start]);
        let written = out.len();
        write_ast_with_names(node, &mut out, names);
        if is_table(node) && has_variable(ast, &out[written..]) {
            out.push_str("[]");
        }
        if span.name == Some(NameText::Qualified) {
            keep_typed_name(&mut out, written, &source[span.coordinates_start..span.end]);
        }

        // A deleted spill anchor writes as `#REF!`, without the suffix.
        if span.spills() && !matches!(node, Ast::InvalidRef) {
            out.push('#');
        }
        let same = out[written..] == source[span.start..span.end]
            || (spelling == Spelling::Typed
                && span.names_same_cells(node, source, &out[written..]));
        if same {
            out.truncate(kept);
        } else {
            copied = span.end;
        }
    });

    // `[@Units]` beside no row of its table becomes `#VALUE!` when the table turns into cells.
    // Then the whole text is written from the tree.
    debug_assert!(
        count == spans.len() || holds_error(ast),
        "{count} references for {} in {source}",
        spans.len()
    );
    if count != spans.len() {
        out.clear();
        if source.starts_with('=') {
            out.push('=');
        }
        write_ast_with_names(ast, &mut out, names);
        return out;
    }
    out.push_str(&source[copied..]);
    out
}

const fn is_table(reference: &Ast) -> bool {
    matches!(reference, Ast::Structured(_) | Ast::UnresolvedStructured(_))
}

/// Whether a LET or LAMBDA in `ast` has a variable called `name`. A table of that name needs
/// its brackets, `Rate[]`: `Rate` alone would be read as the variable.
fn has_variable(ast: &Ast, name: &str) -> bool {
    if let Ast::Name(variable)
    | Ast::LetName { name: variable, .. }
    | Ast::Parameter { name: variable, .. } = ast
    {
        return same_local_name(variable, name);
    }

    // A parameter hides the table also where the LAMBDA never uses it.
    let is_parameter = matches!(ast, Ast::Lambda(definition)
        if definition.parameters.iter().any(|parameter| has_variable(parameter, name)));
    is_parameter || ast.any_child(&mut |child| has_variable(child, name))
}

fn holds_error(ast: &Ast) -> bool {
    matches!(ast, Ast::Error(_)) || ast.any_child(&mut holds_error)
}

/// Whether `ast` holds a defined name bound to the name table.
fn has_defined_name(ast: &Ast) -> bool {
    matches!(ast, Ast::DefinedName(..)) || ast.any_child(&mut has_defined_name)
}

/// Which names of a formula's text and tree [`write_references`] pairs.
#[derive(Clone, Copy)]
struct NamePairing<'n> {
    qualified: bool,
    bare: bool,
    table: Option<&'n NameTable>,
}

impl NamePairing<'_> {
    /// Whether the text of `node` is right whatever the tree says: a name
    /// stays as written, unless it writes the name of a sheet of this
    /// workbook, which a rename may have changed.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node is no name"
    )]
    fn stays_as_written(self, node: &Ast) -> bool {
        match node {
            Ast::DefinedName(used, _) => used.sheet.is_none(),
            Ast::Detached(reference) => matches!(reference.target, Ast::Name(_)),
            Ast::Name(_) | Ast::LetName { .. } | Ast::Parameter { .. } => true,
            _ => false,
        }
    }

    /// Whether `span` of the text is paired.
    const fn takes_text(self, span: &Reference) -> bool {
        match span.name {
            None => true,
            Some(NameText::Qualified) => self.qualified,
            Some(NameText::Bare) => self.bare,
        }
    }

    /// Whether `node` is a name that is paired.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node is no name"
    )]
    fn takes(self, node: &Ast) -> bool {
        let is_qualified = match node {
            Ast::Detached(reference) => matches!(reference.target, Ast::Name(_)),
            Ast::DefinedName(used, _) => {
                !used.sheet.is_none() || self.table.is_some_and(|names| names.is_linked(used.name))
            }
            Ast::Name(_) | Ast::LetName { .. } | Ast::Parameter { .. } => false,
            _ => return false,
        };
        if is_qualified {
            self.qualified
        } else {
            self.bare
        }
    }
}

/// Visit each reference of `ast` in source order: the nodes that
/// [`references`] finds in the text, and the names that `pairing` takes.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node is walked through its children"
)]
fn for_each_reference(ast: &Ast, pairing: NamePairing<'_>, visit: &mut NodeVisit<'_>) {
    match ast {
        Ast::Cell(..)
        | Ast::AbsCell(..)
        | Ast::Range(..)
        | Ast::AbsRange(..)
        | Ast::SheetSpan(_)
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::InvalidRef
        | Ast::Func(Func::TrimRef(_), ..) => visit(ast),
        Ast::Detached(reference) if !matches!(reference.target, Ast::Name(_)) => visit(ast),
        name if pairing.takes(name) => visit(name),
        // The text declares the parameters before the body.
        Ast::Lambda(definition) => {
            for parameter in &definition.parameters {
                for_each_reference(parameter, pairing, visit);
            }
            for_each_reference(&definition.body, pairing, visit);
        }
        // `TAX(A1)`, a call of a defined name, starts with a function's name
        // in the text; `Sheet2!TAX(A1)` with a name on a sheet.
        Ast::UnknownFunc(call)
            if call.name == LAMBDA_CALL
                && matches!(call.args.first(), Some(Ast::DefinedName(used, _))
                    if used.sheet.is_none()) =>
        {
            for argument in call.args.iter().skip(1) {
                for_each_reference(argument, pairing, visit);
            }
        }
        _ => {
            ast.any_child(&mut |child| {
                for_each_reference(child, pairing, visit);
                false
            });
        }
    }
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node is not a deleted reference"
)]
fn is_deleted(reference: &Ast) -> bool {
    match reference {
        Ast::InvalidRef => true,
        Ast::Func(Func::AnchorArray | Func::TrimRef(_), inner, _) => {
            matches!(inner.as_ref(), [Ast::InvalidRef])
        }
        _ => false,
    }
}

fn lex(source: &str) -> Option<Vec<Lexeme<'_>>> {
    // A token is about two bytes of a formula on average, so one
    // allocation holds the tokens of most formulas.
    let mut lexemes: Vec<Lexeme<'_>> = Vec::with_capacity(source.len().div_euclid(2) + TOKEN_SLACK);
    let mut index = 0;
    while index < source.len() {
        let start = index;
        let previous = lexemes.last().map(|lexeme| &lexeme.tok);
        if let Some(tok) = lex_token(source, &mut index, previous).ok()? {
            lexemes.push(Lexeme {
                tok,
                start,
                end: index,
            });
        }
    }
    Some(lexemes)
}

/// The references in source order; [`reference_lead`] reads the shape at
/// each lexeme outside an array constant, which holds values only.
fn references(lexemes: &[Lexeme<'_>]) -> Vec<Reference> {
    let mut found = Vec::with_capacity(lexemes.len().div_euclid(TOKENS_PER_REFERENCE) + 1);
    let mut open_arrays = 0usize;
    let mut index = 0;
    while index < lexemes.len() {
        let in_array = open_arrays > 0;
        index = match (&lexemes[index].tok, in_array) {
            (Tok::LBrace, _) => {
                open_arrays += 1;
                index + 1
            }
            (Tok::RBrace, _) => {
                open_arrays = open_arrays.saturating_sub(1);
                index + 1
            }
            (_, true) => index + 1,
            (_, false) => {
                let lead = reference_lead(lexemes, index);
                if let Some(reference) = lead.reference {
                    found.push(reference);
                }
                lead.next
            }
        };
    }
    found
}

/// What starts at a lexeme outside an array constant, as [`references`]
/// reads it: the reference that starts there, if any, and where reading
/// resumes.
struct Lead {
    /// The reference that starts here, if any.
    reference: Option<Reference>,
    /// The lexeme after the reference, or where reading resumes without one.
    next: usize,
}

impl Lead {
    /// No reference starts here; reading resumes at the lexeme `next`.
    const fn skip(next: usize) -> Self {
        Self {
            reference: None,
            next,
        }
    }

    /// `reference` starts here, and `next` is the lexeme after it.
    const fn found(reference: Reference, next: usize) -> Self {
        Self {
            reference: Some(reference),
            next,
        }
    }
}

/// What starts at lexeme `index`. The shapes follow the parser: a name
/// before `(` is a function, before `[` a table, and before `!` (or as
/// `First:Last!`) a sheet qualifier of the reference after it; a `[...]`
/// before `Sheet!` names another workbook, and any other one is a table
/// reference.
fn reference_lead(lexemes: &[Lexeme<'_>], index: usize) -> Lead {
    let tok = |index: usize| lexemes.get(index).map(|lexeme| &lexeme.tok);
    match (tok(index), tok(index + 1)) {
        (Some(Tok::Ident(..)), Some(Tok::Structured(_))) => {
            Lead::found(Reference::whole(lexemes, index, index + 1), index + 2)
        }
        // `[Budget.xlsx]!Total`: a defined name of another workbook.
        (Some(Tok::Structured(_)), Some(Tok::Bang)) => {
            if matches!(tok(index + 2), Some(Tok::Ident(_, false))) {
                Lead::found(Reference::name(lexemes, index, index + 2), index + 3)
            } else {
                Lead::skip(index + 2)
            }
        }
        // `[Budget.xlsx]Annual!Total`: a sheet-scoped name of another workbook.
        (Some(Tok::Structured(_)), Some(Tok::Ident(_, false)))
            if tok(index + 2) == Some(&Tok::Bang) && names_name_at(lexemes, index + 3) =>
        {
            Lead::found(Reference::name(lexemes, index, index + 3), index + 4)
        }
        (Some(Tok::Structured(_)), Some(Tok::Ident(_, false)))
            if tok(index + 2) == Some(&Tok::Bang) =>
        {
            coordinates_lead(lexemes, index, index + 3, true)
        }
        (Some(Tok::Error(FormulaError::Ref) | Tok::Structured(_)), _) => {
            Lead::found(Reference::whole(lexemes, index, index), index + 1)
        }
        (Some(Tok::Ident(..)), Some(Tok::LParen)) => Lead::skip(index + 2),
        // `Sheet2!Rate`: a name scoped to a sheet, or `Budget.xlsx!Total`.
        (Some(Tok::Ident(..)), Some(Tok::Bang)) if names_name_at(lexemes, index + 2) => {
            Lead::found(Reference::name(lexemes, index, index + 2), index + 3)
        }
        (Some(Tok::Ident(..)), Some(Tok::Bang)) => {
            coordinates_lead(lexemes, index, index + 2, true)
        }
        // `Jan:Mar!A1`; a cell such as `A1` names no sheet, so `A1:Mar!A1`
        // is the range operator between two references.
        (Some(Tok::Ident(first, quoted)), Some(Tok::Colon))
            if (*quoted || parse_a1(first).is_none())
                && matches!(
                    (tok(index + 2), tok(index + 3)),
                    (Some(Tok::Ident(..)), Some(Tok::Bang))
                ) =>
        {
            coordinates_lead(lexemes, index, index + 4, true)
        }
        (Some(Tok::Ident(name, _)), _) => {
            let lead = coordinates_lead(lexemes, index, index, false);
            let is_value = name.eq_ignore_ascii_case("TRUE") || name.eq_ignore_ascii_case("FALSE");
            if lead.reference.is_some() || is_value {
                return lead;
            }
            let bare = Reference {
                name: Some(NameText::Bare),
                ..Reference::whole(lexemes, index, index)
            };
            Lead::found(bare, index + 1)
        }
        (Some(Tok::Num(_)), Some(Tok::Colon | Tok::TrimColon(_))) => {
            coordinates_lead(lexemes, index, index, false)
        }
        _ => Lead::skip(index + 1),
    }
}

/// The cell, spill or range reference that starts at lexeme `start`, with
/// its coordinates at lexeme `coordinates` after a sheet qualifier when
/// `qualified`. Without one there, reading resumes at `coordinates`, or
/// after `start` when they are the same lexeme.
fn coordinates_lead(
    lexemes: &[Lexeme<'_>],
    start: usize,
    coordinates: usize,
    qualified: bool,
) -> Lead {
    match reference_at(lexemes, coordinates, qualified) {
        Some((ast, next)) => Lead::found(
            Reference {
                ast: Some(ast),
                qualified,
                name: None,
                start: lexemes[start].start,
                coordinates_start: lexemes[coordinates].start,
                end: lexemes[next - 1].end,
            },
            next,
        ),
        None => Lead::skip(coordinates.max(start + 1)),
    }
}

/// The cell, spill, range or trim reference that starts at lexeme `index`,
/// after a sheet qualifier when `qualified`, and the index of the lexeme
/// after it.
fn reference_at(lexemes: &[Lexeme<'_>], index: usize, qualified: bool) -> Option<(Ast, usize)> {
    let tok = |index: usize| lexemes.get(index).map(|lexeme| &lexeme.tok);
    let start = AreaEnd::of(tok(index)?)?;

    if let Some(range) = written_range_at(lexemes, index, start, qualified) {
        return Some(range);
    }

    let AreaEnd::Cell(CellRef { row, column, flags }) = start else {
        return None;
    };
    let cell = Ast::Cell(row, column, flags);
    if tok(index + 1) == Some(&Tok::Hash) {
        return Some((Ast::call(Func::AnchorArray, (vec![cell]).into()), index + 2));
    }
    Some((cell, index + 1))
}

/// The written range whose first end `start` is lexeme `index`, as the
/// parser reads one: `:` and an end that forms a range with it and that no
/// `(`, `!` or `[` follows, or after a `qualified` start the sheet named
/// again before the end (`Sheet1!A1:Sheet1!B2`); or a trim operator and an
/// end (`A1:.B9`). `None` when `:` is the range operator after a cell.
fn written_range_at(
    lexemes: &[Lexeme<'_>],
    index: usize,
    start: AreaEnd,
    qualified: bool,
) -> Option<(Ast, usize)> {
    let tok = |index: usize| lexemes.get(index).map(|lexeme| &lexeme.tok);
    let edges = match tok(index + 1) {
        Some(Tok::Colon) => None,
        Some(Tok::TrimColon(edges)) => Some(*edges),
        _ => return None,
    };
    let mut end_index = index + 2;
    let names_sheet = matches!(
        (tok(end_index), tok(end_index + 1)),
        (Some(Tok::Ident(..)), Some(Tok::Bang))
    );
    if qualified && names_sheet && edges.is_none() {
        end_index += 2;
    } else if matches!(
        tok(end_index + 1),
        Some(Tok::LParen | Tok::Bang | Tok::Structured(_))
    ) {
        return None;
    }
    let end = AreaEnd::of(tok(end_index)?)?;
    let AreaRef {
        first_row: r0,
        first_column: c0,
        last_row: r1,
        last_column: c1,
        flags,
    } = area(start, end)?;
    let range = Ast::Range(r0, c0, r1, c1, flags);
    let reference = match edges {
        Some(trim) => Ast::call(Func::TrimRef(trim), Box::new([range])),
        None => range,
    };
    Some((reference, end_index + 1))
}

/// Whether lexeme `at` is a name after a `!`, as the parser reads it: no
/// cell, and no column before `:`.
fn names_name_at(lexemes: &[Lexeme<'_>], at: usize) -> bool {
    let tok = |index: usize| lexemes.get(index).map(|lexeme| &lexeme.tok);
    matches!(tok(at), Some(Tok::Ident(name, false)) if parse_a1(name).is_none())
        && tok(at + 1) != Some(&Tok::Colon)
}
