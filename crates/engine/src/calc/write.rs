use super::*;

/// The formula text of `ast`, with its `=`, written without workbook names
/// ([`WrittenNames::NONE`]).
#[cfg(test)]
pub(crate) fn serialize(ast: &Ast) -> String {
    let mut out = String::from("=");
    write_ast(ast, &mut out);
    out
}

/// Whether a formula is written with the sheet `name` quoted, as in
/// `'Q1 Sales'!A1`: a name with other characters than ASCII letters, digits
/// and `_`, which the parser reads only in quotes, and every name that Excel
/// quotes.
pub(crate) fn sheet_name_needs_quotes(name: &str) -> bool {
    !name
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        || name.is_empty()
        || excel_quotes_sheet_name(name)
}

/// Whether ADDRESS quotes the sheet `name`. Excel does when the name could be
/// read as something else: it starts with a digit, has a character that no
/// name can have, or is or starts like a cell address or a logical value
/// (Excel 16.0). `[Book1]Sheet1` needs no quotes.
pub(crate) fn excel_quotes_sheet_name(name: &str) -> bool {
    let (book, sheet) = name
        .strip_prefix('[')
        .and_then(|rest| rest.split_once(']'))
        .unwrap_or(("", name));
    let is_plain = |ch: char| ch.is_alphanumeric() || matches!(ch, '_' | '\\' | '.' | '?');
    !book.chars().all(is_plain)
        || !sheet.chars().all(is_plain)
        || sheet.starts_with(|first: char| first.is_ascii_digit() || matches!(first, '.' | '?'))
        || sheet.eq_ignore_ascii_case("TRUE")
        || sheet.eq_ignore_ascii_case("FALSE")
        || parse_a1(sheet).is_some()
        || starts_like_r1c1(sheet)
}

/// Whether `name` is `R`, `C` or `RC`, or starts with a row or a column in
/// R1C1 notation, as `R2D2` and `RC1a` do.
fn starts_like_r1c1(name: &str) -> bool {
    /// `Some` with whether the number that `text` starts with is a whole one
    /// from 1 to `most`; `None` without a number.
    fn index(text: &str, most: u32) -> Option<bool> {
        let digits = text.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        let has_fraction = text[digits..]
            .strip_prefix('.')
            .is_some_and(|rest| rest.starts_with(|next: char| next.is_ascii_digit()));
        let is_index = text[..digits]
            .parse()
            .is_ok_and(|number| (1..=most).contains(&number));
        Some(is_index && !has_fraction)
    }
    if ["R", "C", "RC"]
        .iter()
        .any(|bare| name.eq_ignore_ascii_case(bare))
    {
        return true;
    }
    let after_row = match name.strip_prefix(['R', 'r']) {
        Some(rest) => match index(rest, SHEET_ROWS) {
            Some(is_row) => return is_row,
            None => rest,
        },
        None => name,
    };
    after_row
        .strip_prefix(['C', 'c'])
        .and_then(|rest| index(rest, SHEET_COLS))
        .unwrap_or(false)
}

fn write_structured_ref(
    table_name: Option<&str>,
    column_name: &str,
    section: TableSection,
    out: &mut String,
) {
    if let Some(name) = table_name {
        out.push_str(name);
    }
    match section {
        TableSection::Body => {
            out.push('[');
            out.push_str(column_name);
            out.push(']');
        }
        TableSection::CurrentRow => {
            out.push_str("[@");
            out.push_str(column_name);
            out.push(']');
        }
        TableSection::Headers | TableSection::Totals => {
            out.push_str("[[");
            out.push_str(if section == TableSection::Headers {
                "#Headers"
            } else {
                "#Totals"
            });
            out.push_str("],[");
            out.push_str(column_name);
            out.push_str("]]");
        }
    }
}

/// The written name of a 3-D endpoint: its own text while detached, else the
/// workbook's current name for its sheet.
fn span_endpoint_name<'a>(endpoint: &'a SheetSpanEndpoint, names: &'a [String]) -> Option<&'a str> {
    endpoint
        .name
        .as_deref()
        .or_else(|| names.get(endpoint.handle.index()).map(String::as_str))
}

/// What bound references write: the current name of each sheet handle, the
/// table and column names of each table slot, and the spelling of each
/// defined name. Without tables, a bound table reference writes `#REF!`;
/// without names, a defined name writes nothing.
#[derive(Clone, Copy)]
pub(crate) struct WrittenNames<'a> {
    pub(crate) sheets: &'a [String],
    pub(crate) tables: Option<&'a TableSlots>,
    pub(crate) names: Option<&'a crate::store::names::NameTable>,
}

impl WrittenNames<'_> {
    /// For text written with no workbook: every bound sheet or table
    /// reference writes `#REF!`, and a defined name writes nothing.
    pub(crate) const NONE: WrittenNames<'static> = WrittenNames {
        sheets: &[],
        tables: None,
        names: None,
    };
}

pub(crate) fn write_ast(ast: &Ast, out: &mut String) {
    write_ast_with_names(ast, out, &WrittenNames::NONE);
}

/// Writes `ast` as formula text without its `=`, naming bound sheets,
/// tables and defined names through `names`.
pub(crate) fn write_ast_with_names(ast: &Ast, out: &mut String, names: &WrittenNames<'_>) {
    match ast {
        Ast::Num(value) => out.push_str(NumberText::of(*value).as_str()),
        Ast::Str(value) => write_text(value, out),
        Ast::Bool(value) => out.push_str(if *value { "TRUE" } else { "FALSE" }),
        Ast::Error(error) => out.push_str(error.sentinel()),
        Ast::Name(name) => out.push_str(name),
        Ast::LetName { name, .. } => out.push_str(name),
        Ast::DefinedName(id, _) => {
            if let Some(table) = names.names {
                table.write_spelling(*id, names.sheets, out);
            }
        }
        Ast::UnresolvedStructured(reference) => write_structured_ref(
            reference.table_name.as_deref(),
            &reference.column_name,
            reference.section,
            out,
        ),
        Ast::Structured(reference) => write_bound_structured_ref(reference, names, out),
        Ast::Cell(row, column, flags) => write_a1(*row, *column, *flags, out),
        Ast::SheetCell(reference) => write_detached_cell(reference, out),
        Ast::AbsCell(sheet, row, column, flags) => {
            if write_bound_sheet(sheet.handle, flags.quoted(), names, out) {
                write_a1(*row, *column, *flags, out);
            }
        }
        Ast::Range(r0, c0, r1, c1, flags) => write_area(
            CellRef::new(*r0, *c0, flags.start),
            CellRef::new(*r1, *c1, flags.end),
            out,
        ),
        Ast::SheetRange(reference) => write_detached_range(reference, out),
        Ast::AbsRange(sheet, r0, c0, r1, c1, flags) => {
            if write_bound_sheet(sheet.handle, flags.start.quoted(), names, out) {
                write_area(
                    CellRef::new(*r0, *c0, flags.start),
                    CellRef::new(*r1, *c1, flags.end),
                    out,
                );
            }
        }
        Ast::SheetSpan(span) => write_sheet_span(span, names, out),
        Ast::Missing => {}
        #[cfg(feature = "analysis")]
        Ast::Parameter { name, .. } => out.push_str(name),
        #[cfg(feature = "analysis")]
        Ast::Lambda(definition) => write_lambda(definition, out, names),
        #[cfg(feature = "analysis")]
        Ast::RegexPattern(pattern) => write_text(pattern.text(), out),
        Ast::InvalidRef => out.push_str("#REF!"),
        Ast::Array(array) => write_array_literal(array, out),
        Ast::LetSlot { expression, .. } => write_ast_with_names(expression, out, names),
        Ast::Func(Func::AnchorArray, arguments, _) if arguments.len() == 1 => {
            write_spill_ref(&arguments[0], out, names);
        }
        Ast::Func(Func::Union, areas, _) => write_union(areas, out, names),
        Ast::Func(Func::Intersect, operands, _) => write_intersection(operands, out, names),
        Ast::Func(Func::RangeOp, operands, _) => write_range_chain(operands, out, names),
        Ast::Func(Func::TrimRef(edges), range, _) => write_trim_ref(*edges, range, out, names),
        Ast::Func(Func::Single, arguments, _) if arguments.len() == 1 => {
            write_implicit_intersection(&arguments[0], out, names);
        }
        Ast::Func(func, arguments, _) => write_call(func_name(*func), arguments, out, names),
        #[cfg(feature = "analysis")]
        Ast::UnknownFunc(call) if call.name == crate::eval::analysis::lambda::CALL => {
            write_lambda_call(&call.args, out, names);
        }
        Ast::UnknownFunc(call) => write_call(&call.name, &call.args, out, names),
        Ast::Bin(op, left, right, _) => write_infix(left, op_symbol(*op), right, out, names),
        Ast::Cmp(op, left, right, _) => write_infix(left, cmp_symbol(*op), right, out, names),
        Ast::Neg(inner, _) => write_unary("-(", inner, ")", out, names),
        Ast::Pos(inner, _) => write_unary("+(", inner, ")", out, names),
        Ast::Percent(inner, _) => write_unary("(", inner, ")%", out, names),
    }
}

/// Writes a union as its areas separated by `,`, in parentheses.
#[inline]
fn write_union(areas: &[Ast], out: &mut String, names: &WrittenNames<'_>) {
    out.push('(');
    write_arguments(areas, out, names);
    out.push(')');
}

/// Writes a sign or percent operation as its operand between `open` and
/// `close`, which hold the operator and the operand's parentheses.
#[inline]
fn write_unary(open: &str, operand: &Ast, close: &str, out: &mut String, names: &WrittenNames<'_>) {
    out.push_str(open);
    write_ast_with_names(operand, out, names);
    out.push_str(close);
}

/// Writes a bound table reference with the current names of its table and
/// column, or `#REF!` when either is gone or `names` has no tables.
#[inline]
fn write_bound_structured_ref(
    reference: &StructuredRef,
    names: &WrittenNames<'_>,
    out: &mut String,
) {
    let bound = names.tables.and_then(|tables| {
        let table = tables.get(reference.table)?;
        Some((table.name.as_str(), table.column_at(reference.column)?))
    });
    let Some((table_name, column)) = bound else {
        out.push_str("#REF!");
        return;
    };
    write_structured_ref(
        reference.qualified.then_some(table_name),
        &column.name,
        reference.section,
        out,
    );
}

/// Writes the current name of the sheet with `handle` and its `!`, and
/// returns true. For a sheet `names` does not hold, writes `#REF!` in place
/// of the whole reference and returns false.
#[inline]
fn write_bound_sheet(
    handle: SheetHandle,
    quoted: bool,
    names: &WrittenNames<'_>,
    out: &mut String,
) -> bool {
    let Some(name) = names.sheets.get(handle.index()) else {
        out.push_str("#REF!");
        return false;
    };
    write_sheet_name(name, quoted, out);
    out.push('!');
    true
}

/// Writes a cell reference to a sheet named in its own text, as `Sheet!A1`.
#[inline]
fn write_detached_cell(reference: &DetachedCellRef, out: &mut String) {
    let DetachedCellRef {
        sheet,
        row,
        column,
        flags,
    } = reference;

    write_sheet_name(&sheet.name, sheet.quoted, out);
    out.push('!');
    write_a1(*row, *column, *flags, out);
}

/// Writes a range reference to a sheet named in its own text, as
/// `Sheet!A1:B2`.
#[inline]
fn write_detached_range(reference: &DetachedRangeRef, out: &mut String) {
    let DetachedRangeRef {
        sheet,
        row_start: r0,
        col_start: c0,
        row_end: r1,
        col_end: c1,
        flags,
    } = reference;

    write_sheet_name(&sheet.name, sheet.quoted, out);
    out.push('!');
    write_area(
        CellRef::new(*r0, *c0, flags.start),
        CellRef::new(*r1, *c1, flags.end),
        out,
    );
}

/// Writes a 3-D reference as `First:Last!A1` or `First:Last!A1:B2`, or
/// `#REF!` when an endpoint sheet has no name.
#[inline]
fn write_sheet_span(span: &SheetSpanRef, names: &WrittenNames<'_>, out: &mut String) {
    let (Some(first), Some(last)) = (
        span_endpoint_name(&span.first, names.sheets),
        span_endpoint_name(&span.last, names.sheets),
    ) else {
        out.push_str("#REF!");
        return;
    };
    // Excel quotes the whole span once: `'Sheet 1:Sheet 3'!A1`.
    if span.first.quoted || span.last.quoted {
        out.push('\'');
        out.push_str(&first.replace('\'', "''"));
        out.push(':');
        out.push_str(&last.replace('\'', "''"));
        out.push('\'');
    } else {
        out.push_str(first);
        out.push(':');
        out.push_str(last);
    }
    out.push('!');
    if span.cell {
        write_a1(span.row_start, span.col_start, span.flags.start, out);
    } else {
        write_area(
            CellRef::new(span.row_start, span.col_start, span.flags.start),
            CellRef::new(span.row_end, span.col_end, span.flags.end),
            out,
        );
    }
}

/// Writes an array constant as `{1,2;3,4}`: `,` between the values of a row
/// and `;` between rows.
#[inline]
fn write_array_literal(array: &ArrayLiteral, out: &mut String) {
    let ArrayLiteral { columns, values } = array;

    out.push('{');
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            out.push(if index % *columns as usize == 0 {
                ';'
            } else {
                ','
            });
        }
        match value {
            Value::Number(number) => out.push_str(NumberText::of(*number).as_str()),
            Value::Text(text) => write_text(text, out),
            Value::Bool(flag) => out.push_str(if *flag { "TRUE" } else { "FALSE" }),
            Value::Error(error) => out.push_str(error.sentinel()),
            Value::Blank => {}
        }
    }
    out.push('}');
}

/// Writes `args` separated by `,`, without parentheses.
#[inline]
fn write_arguments(arguments: &[Ast], out: &mut String, names: &WrittenNames<'_>) {
    for (index, argument) in arguments.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        write_ast_with_names(argument, out, names);
    }
}

#[inline]
fn write_call(name: &str, arguments: &[Ast], out: &mut String, names: &WrittenNames<'_>) {
    out.push_str(name);
    out.push('(');
    write_arguments(arguments, out, names);
    out.push(')');
}

/// Writes a LAMBDA as `LAMBDA(parameter,...,body)`.
#[cfg(feature = "analysis")]
#[inline]
fn write_lambda(definition: &LambdaDefinition, out: &mut String, names: &WrittenNames<'_>) {
    out.push_str(func_name(Func::Analysis(crate::eval::analysis::LAMBDA_ID)));
    out.push('(');
    for parameter in &definition.parameters {
        write_ast_with_names(parameter, out, names);
        out.push(',');
    }
    write_ast_with_names(&definition.body, out, names);
    out.push(')');
}

/// Writes an immediate call of a lambda, whose first argument is the
/// callee, as `callee(arg,...)`.
#[cfg(feature = "analysis")]
#[inline]
fn write_lambda_call(arguments: &[Ast], out: &mut String, names: &WrittenNames<'_>) {
    if let Some(callee) = arguments.first() {
        write_ast_with_names(callee, out, names);
    }
    out.push('(');
    write_arguments(arguments.get(1..).unwrap_or_default(), out, names);
    out.push(')');
}

/// Writes a spill reference as its anchor with the `#` suffix.
#[inline]
fn write_spill_ref(anchor: &Ast, out: &mut String, names: &WrittenNames<'_>) {
    write_ast_with_names(anchor, out, names);
    // A deleted anchor writes as #REF!, which has no spill suffix.
    if !matches!(anchor, Ast::InvalidRef) {
        out.push('#');
    }
}

/// Writes an intersection as its operands separated by spaces.
#[inline]
fn write_intersection(operands: &[Ast], out: &mut String, names: &WrittenNames<'_>) {
    for (index, operand) in operands.iter().enumerate() {
        if index > 0 {
            out.push(' ');
        }
        // A signed or percent operand needs its own parentheses, or the sign
        // or `%` would apply to the whole intersection when parsed again.
        let signed = matches!(operand, Ast::Neg(..) | Ast::Pos(..) | Ast::Percent(..));
        if signed {
            out.push('(');
        }
        write_ast_with_names(operand, out, names);
        if signed {
            out.push(')');
        }
    }
}

/// Writes the range operator's operands separated by `:`. An operand that
/// is not one primary keeps its parentheses (`(A1:C3 B2:D4):B5`), and so
/// does one that would read as the end of a written range that starts with
/// the operand before it, so `A1:(A2:A3)` is not read as `A1:A2:A3`.
#[cold]
fn write_range_chain(operands: &[Ast], out: &mut String, names: &WrittenNames<'_>) {
    let mut previous: Option<&Ast> = None;
    for operand in operands {
        let grouped = match previous {
            None => matches!(operand, Ast::Func(Func::Intersect | Func::Single, ..)),
            Some(before) => {
                out.push(':');
                matches!(operand, Ast::Func(Func::Intersect | Func::TrimRef(_), ..))
                    || (is_lone_cell(before) && matches!(operand, Ast::Cell(..) | Ast::Range(..)))
            }
        };
        if grouped {
            out.push('(');
        }
        write_ast_with_names(operand, out, names);
        if grouped {
            out.push(')');
        }
        previous = Some(operand);
    }
}

/// Whether `operand` is written as one cell, which a `:` and a cell or a
/// range after it would join into a written range.
const fn is_lone_cell(operand: &Ast) -> bool {
    matches!(
        operand,
        Ast::Cell(..) | Ast::AbsCell(..) | Ast::SheetCell(..)
    )
}

/// Writes a trim reference as its range with the trim operator in place of
/// its `:`. A range that a row or column edit deleted writes as `#REF!`.
#[cold]
fn write_trim_ref(edges: TrimEdges, range: &[Ast], out: &mut String, names: &WrittenNames<'_>) {
    let start = out.len();
    write_arguments(range, out, names);
    // The range's own `:` is the last one: a sheet name before it can hold
    // `:` only inside quotes.
    if let Some(colon) = out.get(start..).and_then(|written| written.rfind(':')) {
        let at = start + colon;
        out.replace_range(at..=at, edges.operator());
    }
}

#[inline]
fn write_implicit_intersection(operand: &Ast, out: &mut String, names: &WrittenNames<'_>) {
    out.push('@');
    // `@` takes the operand right after it, so a signed, percent or
    // intersection operand needs its own parentheses.
    let grouped = matches!(
        operand,
        Ast::Neg(..) | Ast::Pos(..) | Ast::Percent(..) | Ast::Func(Func::Intersect, ..)
    );
    if grouped {
        out.push('(');
    }
    write_ast_with_names(operand, out, names);
    if grouped {
        out.push(')');
    }
}

/// Writes a binary or comparison operation as `(left<operator>right)`.
#[inline]
fn write_infix(
    left: &Ast,
    operator: &str,
    right: &Ast,
    out: &mut String,
    names: &WrittenNames<'_>,
) {
    out.push('(');
    write_ast_with_names(left, out, names);
    out.push_str(operator);
    write_ast_with_names(right, out, names);
    out.push(')');
}

const fn op_symbol(op: Op) -> &'static str {
    match op {
        Op::Add => "+",
        Op::Sub => "-",
        Op::Mul => "*",
        Op::Div => "/",
        Op::Pow => "^",
        Op::Concat => "&",
    }
}

const fn cmp_symbol(op: CmpOp) -> &'static str {
    match op {
        CmpOp::Eq => "=",
        CmpOp::Ne => "<>",
        CmpOp::Lt => "<",
        CmpOp::Le => "<=",
        CmpOp::Gt => ">",
        CmpOp::Ge => ">=",
    }
}

fn write_text(value: &str, out: &mut String) {
    out.push('"');
    out.push_str(&value.replace('"', "\"\""));
    out.push('"');
}

pub(crate) fn write_sheet_name(name: &str, quoted: bool, out: &mut String) {
    if quoted {
        out.push('\'');
        out.push_str(&name.replace('\'', "''"));
        out.push('\'');
    } else {
        out.push_str(name);
    }
}

/// Writes the range between corners `start` and `end`, in the short form
/// when it covers whole rows (`2:3`) or whole columns (`B:C`). A range over
/// every cell is written as rows, as Excel writes `1:1048576`.
fn write_area(start: CellRef, end: CellRef, out: &mut String) {
    if spans_all_cols(start.column, end.column) {
        write_absolute_marker(start.flags.row_abs(), out);
        out.push_str(&(u64::from(start.row) + 1).to_string());
        out.push(':');
        write_absolute_marker(end.flags.row_abs(), out);
        out.push_str(&(u64::from(end.row) + 1).to_string());
    } else if spans_all_rows(start.row, end.row) {
        write_absolute_marker(start.flags.col_abs(), out);
        write_col(start.column, out);
        out.push(':');
        write_absolute_marker(end.flags.col_abs(), out);
        write_col(end.column, out);
    } else {
        write_a1(start.row, start.column, start.flags, out);
        out.push(':');
        write_a1(end.row, end.column, end.flags, out);
    }
}

fn write_absolute_marker(absolute: bool, out: &mut String) {
    if absolute {
        out.push('$');
    }
}

fn write_a1(row: u32, column: u32, flags: RefFlags, out: &mut String) {
    if flags.col_abs() {
        out.push('$');
    }
    write_col(column, out);
    if flags.row_abs() {
        out.push('$');
    }
    out.push_str(&(u64::from(row) + 1).to_string());
}

/// Append the A1 letters of a 0-based column (`0` → `A`, `26` → `AA`).
pub(crate) fn write_col(mut column: u32, out: &mut String) {
    let mut letters = [0u8; 7];
    let mut index = letters.len();
    loop {
        index -= 1;
        letters[index] = b'A' + (column % 26) as u8;
        if column < 26 {
            break;
        }
        column = column.div_euclid(26) - 1;
    }
    out.extend(letters[index..].iter().map(|&letter| char::from(letter)));
}
