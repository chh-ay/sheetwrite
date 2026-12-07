//! `Ast` back to formula text.

use super::*;

/// The formula text of `ast`, with its `=`, written without workbook names
/// ([`WrittenNames::NONE`]).
#[cfg(test)]
pub(crate) fn serialize(ast: &Ast) -> String {
    let mut out = String::from("=");
    write_ast(ast, &mut out);
    out
}

/// Whether a reference must quote the sheet `name`, as in `'Q1 Sales'!A1`.
pub(crate) fn sheet_name_needs_quotes(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return true;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return true;
    }
    if chars.any(|ch| !(ch.is_ascii_alphanumeric() || ch == '_')) {
        return true;
    }
    parse_a1(name).is_some()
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
        .or_else(|| names.get(endpoint.handle as usize).map(String::as_str))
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
        Ast::Structured(reference) => {
            let bound = names.tables.and_then(|tables| {
                let table = tables.get(reference.table)?;
                Some((table.name.as_str(), table.column_at(reference.col)?))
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
        Ast::Cell(row, col, flags) => write_a1(*row, *col, *flags, out),
        Ast::SheetCell(reference) => {
            let DetachedCellRef {
                sheet,
                row,
                col,
                flags,
            } = &**reference;

            write_sheet_name(&sheet.name, sheet.quoted, out);
            out.push('!');
            write_a1(*row, *col, *flags, out);
        }
        Ast::AbsCell(sheet, row, col, flags) => {
            let Some(name) = names.sheets.get(sheet.handle as usize) else {
                out.push_str("#REF!");
                return;
            };
            write_sheet_name(name, flags.quoted(), out);
            out.push('!');
            write_a1(*row, *col, *flags, out);
        }
        Ast::Range(r0, c0, r1, c1, flags) => write_area(
            CellParts::new(*r0, *c0, flags.start),
            CellParts::new(*r1, *c1, flags.end),
            out,
        ),
        Ast::SheetRange(reference) => {
            let DetachedRangeRef {
                sheet,
                row_start: r0,
                col_start: c0,
                row_end: r1,
                col_end: c1,
                flags,
            } = &**reference;

            write_sheet_name(&sheet.name, sheet.quoted, out);
            out.push('!');
            write_area(
                CellParts::new(*r0, *c0, flags.start),
                CellParts::new(*r1, *c1, flags.end),
                out,
            );
        }
        Ast::AbsRange(sheet, r0, c0, r1, c1, flags) => {
            let Some(name) = names.sheets.get(sheet.handle as usize) else {
                out.push_str("#REF!");
                return;
            };
            write_sheet_name(name, flags.start.quoted(), out);
            out.push('!');
            write_area(
                CellParts::new(*r0, *c0, flags.start),
                CellParts::new(*r1, *c1, flags.end),
                out,
            );
        }
        Ast::SheetSpan(span) => {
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
                    CellParts::new(span.row_start, span.col_start, span.flags.start),
                    CellParts::new(span.row_end, span.col_end, span.flags.end),
                    out,
                );
            }
        }
        Ast::Missing => {}
        #[cfg(feature = "analysis")]
        Ast::Parameter { name, .. } => out.push_str(name),
        #[cfg(feature = "analysis")]
        Ast::Lambda(definition) => {
            out.push_str(func_name(Func::Analysis(crate::eval::analysis::LAMBDA_ID)));
            out.push('(');
            for parameter in &definition.parameters {
                write_ast_with_names(parameter, out, names);
                out.push(',');
            }
            write_ast_with_names(&definition.body, out, names);
            out.push(')');
        }
        #[cfg(feature = "analysis")]
        Ast::RegexPattern(pattern) => write_text(pattern.text(), out),
        Ast::InvalidRef => out.push_str("#REF!"),
        Ast::Array(array) => {
            let ArrayLiteral { cols, values } = &**array;

            out.push('{');
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    out.push(if index % *cols as usize == 0 {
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
        Ast::LetSlot { expression, .. } => write_ast_with_names(expression, out, names),
        Ast::Func(Func::AnchorArray, args, _) if args.len() == 1 => {
            write_ast_with_names(&args[0], out, names);
            // A deleted anchor writes as #REF!, which has no spill suffix.
            if !matches!(args[0], Ast::InvalidRef) {
                out.push('#');
            }
        }
        Ast::Func(Func::Union, areas, _) => {
            out.push('(');
            for (index, area) in areas.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_ast_with_names(area, out, names);
            }
            out.push(')');
        }
        Ast::Func(Func::Intersect, operands, _) => {
            for (index, operand) in operands.iter().enumerate() {
                if index > 0 {
                    out.push(' ');
                }
                // A signed or percent operand needs its own parentheses, or
                // the sign or `%` would apply to the whole intersection when
                // parsed again.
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
        Ast::Func(Func::Single, args, _) if args.len() == 1 => {
            out.push('@');
            // `@` takes the operand right after it, so a signed, percent or
            // intersection operand needs its own parentheses.
            let grouped = matches!(
                args[0],
                Ast::Neg(..) | Ast::Pos(..) | Ast::Percent(..) | Ast::Func(Func::Intersect, ..)
            );
            if grouped {
                out.push('(');
            }
            write_ast_with_names(&args[0], out, names);
            if grouped {
                out.push(')');
            }
        }
        Ast::Func(func, args, _) => {
            out.push_str(func_name(*func));
            out.push('(');
            for (index, arg) in args.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_ast_with_names(arg, out, names);
            }
            out.push(')');
        }
        #[cfg(feature = "analysis")]
        Ast::UnknownFunc(call) if call.name == crate::eval::analysis::lambda::CALL => {
            let UnknownCall { args, .. } = &**call;

            if let Some(callee) = args.first() {
                write_ast_with_names(callee, out, names);
            }
            out.push('(');
            for (index, argument) in args.iter().skip(1).enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_ast_with_names(argument, out, names);
            }
            out.push(')');
        }
        Ast::UnknownFunc(call) => {
            let UnknownCall { name, args } = &**call;

            out.push_str(name);
            out.push('(');
            for (index, arg) in args.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_ast_with_names(arg, out, names);
            }
            out.push(')');
        }
        Ast::Bin(op, left, right, _) => {
            out.push('(');
            write_ast_with_names(left, out, names);
            out.push(match op {
                Op::Add => '+',
                Op::Sub => '-',
                Op::Mul => '*',
                Op::Div => '/',
                Op::Pow => '^',
                Op::Concat => '&',
            });
            write_ast_with_names(right, out, names);
            out.push(')');
        }
        Ast::Cmp(op, left, right, _) => {
            out.push('(');
            write_ast_with_names(left, out, names);
            out.push_str(match op {
                CmpOp::Eq => "=",
                CmpOp::Ne => "<>",
                CmpOp::Lt => "<",
                CmpOp::Le => "<=",
                CmpOp::Gt => ">",
                CmpOp::Ge => ">=",
            });
            write_ast_with_names(right, out, names);
            out.push(')');
        }
        Ast::Neg(inner, _) => {
            out.push_str("-(");
            write_ast_with_names(inner, out, names);
            out.push(')');
        }
        Ast::Pos(inner, _) => {
            out.push_str("+(");
            write_ast_with_names(inner, out, names);
            out.push(')');
        }
        Ast::Percent(inner, _) => {
            out.push('(');
            write_ast_with_names(inner, out, names);
            out.push_str(")%");
        }
    }
}

fn write_text(value: &str, out: &mut String) {
    out.push('"');
    out.push_str(&value.replace('"', "\"\""));
    out.push('"');
}

/// Write the sheet `name` of a reference, between quotes when `quoted`.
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
fn write_area(start: CellParts, end: CellParts, out: &mut String) {
    if spans_all_cols(start.col, end.col) {
        write_absolute_marker(start.flags.row_abs(), out);
        out.push_str(&(u64::from(start.row) + 1).to_string());
        out.push(':');
        write_absolute_marker(end.flags.row_abs(), out);
        out.push_str(&(u64::from(end.row) + 1).to_string());
    } else if spans_all_rows(start.row, end.row) {
        write_absolute_marker(start.flags.col_abs(), out);
        write_col(start.col, out);
        out.push(':');
        write_absolute_marker(end.flags.col_abs(), out);
        write_col(end.col, out);
    } else {
        write_a1(start.row, start.col, start.flags, out);
        out.push(':');
        write_a1(end.row, end.col, end.flags, out);
    }
}

fn write_absolute_marker(absolute: bool, out: &mut String) {
    if absolute {
        out.push('$');
    }
}

fn write_a1(row: u32, col: u32, flags: RefFlags, out: &mut String) {
    if flags.col_abs() {
        out.push('$');
    }
    write_col(col, out);
    if flags.row_abs() {
        out.push('$');
    }
    out.push_str(&(u64::from(row) + 1).to_string());
}

/// Append the A1 letters of a 0-based column (`0` → `A`, `26` → `AA`).
pub(crate) fn write_col(mut col: u32, out: &mut String) {
    let mut letters = [0u8; 7];
    let mut index = letters.len();
    loop {
        index -= 1;
        letters[index] = b'A' + (col % 26) as u8;
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
    }
    out.push_str(std::str::from_utf8(&letters[index..]).expect("ASCII column letters"));
}
