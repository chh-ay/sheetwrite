//! Formula parser and reference rewriting for the formula engine.
//!
//! Grammar (A1 references with optional sheet qualifiers):
//!   expr       := concat (comparison concat)?
//!   concat     := additive ('&' additive)*
//!   additive   := term (('+' | '-') term)*
//!   term       := power (('*' | '/') power)*
//!   power      := postfix ('^' postfix)*
//!   postfix    := unary ('%')*
//!   unary      := ('+' | '-') unary | '@'? reference
//!   reference  := chain (' ' chain)*
//!   chain      := operand (':' ('@' reference | operand))*
//!   operand    := primary ('(' args ')')*
//!   primary    := number | string | array | '(' expr (',' expr)* ')' | func '(' args ')'
//!                 | range '#'? | cell '#'? | name | name? brackets
//!   range      := cell colon cell | letters colon letters | digits colon digits
//!   colon      := ':' | ':.' | '.:' | '.:.'
//!   array      := '{' row (';' row)* '}'
//!   row        := constant (',' constant)*
//!   constant   := ('+' | '-')? number | string | TRUE | FALSE | error
//!   brackets   := '[' '@'? columns? ']' | '[' section (',' section)* (',' columns)? ']'
//!   section    := '[#All]' | '[#Data]' | '[#Headers]' | '[#Totals]' | '[#This Row]'
//!   columns    := column | '[' column ']' (':' '[' column ']')?
//!   number     := (digits ('.' digits?)? | '.' digits) (('E' | 'e') ('+' | '-')? digits)?
//!
//! The brackets of a table reference hold a section alone without brackets of
//! its own (`Sales[#All]`); `table_reference` has its two spellings.
//!
//! `:` between the two ends of a written range makes that range (`A1:B2`).
//! Between any other references it is the range operator, which covers the
//! smallest range around its operands (`A1:A2:A5`, `A1:INDEX(B1:B9,3)`), and
//! an operand that can never be a reference is refused. The trim forms `:.`,
//! `.:` and `.:.` join only a written range's ends and leave out its blank
//! rows and columns after, before or around the values.
//!
//! A space between two references is the intersection operator. It binds
//! tighter than every other operator except `:`. A comma inside parentheses
//! that do not belong to a call joins areas into a union; in a defined
//! name's formula (`parse_name`), so does a comma outside them. With the
//! `analysis` feature, `(args)` after a primary calls its value as a LAMBDA,
//! as in `LAMBDA(x, x + 1)(2)`. `@` before an operand is Excel's implicit
//! intersection operator: it reads the operand as one value.
//!
//! Every row of an array constant must have the same number of columns.
//!
//! Cell references accept optional absolute markers (`$A$1`, `A$1`, `$A1`).
//! A reference is a cell only inside the sheet's limits (`XFD1048576`); a
//! token past them, such as `XYZ1`, is a name. `A:C` and `1:3` are whole
//! columns and rows. They are stored as ranges that span the other axis, and
//! such a range is always written back in the short form, as Excel does.
//! Sheet-qualified references keep the sheet name until `CellStore` resolves it
//! to a sheet handle at formula-ingest time.
//!
//! This module parses formula text, writes trees back as text, binds sheet,
//! table and name references, and rewrites references after row, column,
//! sheet and table edits.

use sheetwrite_base::Axis;

use crate::float_text::NumberText;
use crate::memory::MemoryOwnerStats;
use crate::sheet_handle::SheetHandle;
use crate::tables::TableSlots;
use crate::types::{FormulaError, Value, FORMULA_RECURSION_LIMIT};
use std::{borrow::Cow, cmp::Ordering, rc::Rc};

/// Bounds syntax recursion below the evaluator limit because each parenthesized
/// expression traverses the complete precedence stack.
pub(crate) const PARSE_RECURSION_LIMIT: usize = 64;

pub(crate) const SHEET_ROWS: u32 = Axis::Row.length();
pub(crate) const SHEET_COLS: u32 = Axis::Column.length();

mod address;
mod ast;
mod binding;
mod functions;
mod lexer;
mod parser;
mod refs;
mod relative;
mod rename;
mod signatures;
mod structural;
mod table_reference;
mod template;
#[cfg(test)]
mod tests;
mod write;

pub(crate) use sheetwrite_base::a1_notation::excel_quotes_sheet_name;
pub(crate) use sheetwrite_base::a1_notation::sheet_name_needs_quotes;
pub(crate) use sheetwrite_base::a1_notation::write_column_letters;
pub(crate) use sheetwrite_base::a1_notation::write_sheet_name;
pub(crate) use sheetwrite_base::name_key;
pub(crate) use sheetwrite_base::sheet_name_key;
pub(crate) use sheetwrite_base::NameKey;
pub(crate) use sheetwrite_base::SheetNameKey;

pub(crate) use address::*;
pub(crate) use ast::*;
pub(crate) use binding::*;
pub(crate) use functions::*;
pub(crate) use lexer::*;
pub(crate) use parser::*;
pub(crate) use refs::*;
pub(crate) use relative::*;
pub(crate) use rename::*;
pub(crate) use signatures::is_left_out_when_empty;
pub(crate) use signatures::is_required_argument;
pub(crate) use signatures::needs_list_values;
pub(crate) use signatures::profile_of;
pub(crate) use structural::*;
pub(crate) use table_reference::*;
pub(crate) use template::*;
pub(crate) use write::*;
