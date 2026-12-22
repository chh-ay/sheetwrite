//! Information functions: the `IS*` tests, TYPE, N, T, ERROR.TYPE,
//! ISNONTEXT, ISREF, FORMULATEXT, ISFORMULA, CELL, INFO, SHEET and SHEETS,
//! plus HYPERLINK, which returns its display value. FORMULATEXT, ISFORMULA,
//! CELL and ISREF describe a referenced cell instead of computing with its
//! value.

use super::matrix::{add_text_bytes, optional_ast, range_from_ast, EvalMatrix};
use super::place::current_formula_origin;
use super::reference::is_runtime_reference;
use super::{address_text, EvalAt, EvalPass};
use crate::calc::{sheet_name_key, Ast, Func};
use crate::convert::{f64_from_usize, usize_from_u32};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{cell_key, AbsCellKey, CellRange, EvalResult, FormulaError, Value};

/// Excel returns `#N/A` from FORMULATEXT for formulas longer than its
/// formula-length limit, in characters.
const MAX_FORMULA_TEXT_CHARS: usize = 8_192;

/// Absolute row and column markers, as in `ADDRESS(row, col, 1)`.
const ABSOLUTE_ADDRESS: i32 = 1;

impl CellStore {
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "callers pass only the functions matched here; listing the 200 other Func variants adds nothing"
    )]
    pub(super) fn eval_info_func(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        let EvalAt { sheet, depth } = at;
        let result = match func {
            Func::FormulaText | Func::IsFormula => match arguments {
                [reference] => self.formula_at_reference(func, reference, at, pass),
                _ => Err(FormulaError::Value),
            },
            Func::Hyperlink => self.hyperlink_value(arguments, sheet, pass, depth),
            Func::Cell => self.cell_info(arguments, sheet, pass, depth),
            Func::ErrorType | Func::IsNonText => match arguments {
                [value] => Ok(value_information(
                    func,
                    self.eval_ast(value, sheet, pass, depth + 1),
                )),
                _ => Err(FormulaError::Value),
            },
            Func::IsRef => match arguments {
                [value] => Ok(Value::Bool(self.is_reference(value, sheet, pass, depth))),
                _ => Err(FormulaError::Value),
            },
            Func::Info => match arguments {
                [type_text] => self.environment_info(type_text, sheet, pass, depth),
                _ => Err(FormulaError::Value),
            },
            Func::Sheet => self.sheet_number(arguments, sheet, pass, depth),
            Func::Sheets => self.sheet_count(arguments, sheet, pass, depth),
            _ => unreachable!("eval_info_func handles only the information functions"),
        };

        result.unwrap_or_else(Value::Error)
    }

    /// The top-left cell of a reference argument, or of the reference a call
    /// such as INDEX returns. A deleted reference is `#REF!`; any other value
    /// is `#VALUE!`, after its own error, as Excel reports a non-reference
    /// argument.
    fn reference_cell(
        &self,
        reference: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<AbsCellKey, FormulaError> {
        // A union's first area, as Excel reads `FORMULATEXT((A1,B1))`.
        if let Ast::Func(Func::Union, areas, _) = reference {
            let first = areas.first().ok_or(FormulaError::Value)?;
            return self.reference_cell(first, sheet, pass, depth + 1);
        }
        let range = self.operand_reference(reference, EvalAt::new(sheet, depth + 1), pass)?;

        let target = range.sheet;
        let in_bounds = self.is_live(target)
            && self.sheets[target].cells.contains_cell(
                usize_from_u32(range.row_start),
                usize_from_u32(range.col_start),
            );
        if !in_bounds {
            return Err(FormulaError::Ref);
        }

        Ok(AbsCellKey {
            sheet: range.sheet,
            row: range.row_start,
            column: range.col_start,
        })
    }

    /// FORMULATEXT and ISFORMULA read the formula entry only, never the
    /// referenced value. The reference is still a dependency, so a formula
    /// that reads its own cell is a cycle. Host-linked reference cells and
    /// spilled cells hold no formula source.
    fn formula_at_reference(
        &self,
        func: Func,
        reference: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<Value, FormulaError> {
        let EvalAt { sheet, depth } = at;
        let cell = self.reference_cell(reference, sheet, pass, depth)?;
        self.formula_at_cell(func, cell)
    }

    /// FORMULATEXT or ISFORMULA of one cell, which may lie past the sheet's
    /// cells and then holds no formula.
    fn formula_at_cell(&self, func: Func, cell: AbsCellKey) -> Result<Value, FormulaError> {
        let data = &self.sheets[cell.sheet];
        let (row, column) = (usize_from_u32(cell.row), usize_from_u32(cell.column));
        if data.cells.contains_cell(row, column) && !data.cells.is_loaded(row, column) {
            return Err(FormulaError::Loading);
        }

        let source = cell_key(row, column)
            .and_then(|key| data.formulas.get(key, &self.formula_slots))
            .filter(|entry| entry.is_formula())
            .map(|entry| entry.source(&self.written_names()));
        if func == Func::IsFormula {
            return Ok(Value::Bool(source.is_some()));
        }

        match source {
            Some(formula_text) if formula_text.chars().count() <= MAX_FORMULA_TEXT_CHARS => {
                Ok(Value::text(&*formula_text))
            }
            _ => Err(FormulaError::Na),
        }
    }

    /// FORMULATEXT or ISFORMULA of a reference to several cells: one result
    /// for each cell, as Excel spills them. A union gives its first area
    /// (verified in Excel 16.0.20625).
    pub(super) fn formula_info_matrix(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalMatrix, FormulaError> {
        let [reference] = arguments else {
            return Err(FormulaError::Value);
        };
        let area = self.formula_info_area(reference, at, pass)?;
        if !self.is_live(area.sheet) {
            return Err(FormulaError::Ref);
        }
        let rows = usize_from_u32(area.row_end - area.row_start) + 1;
        let columns = usize_from_u32(area.col_end - area.col_start) + 1;
        let cells = EvalMatrix::validate_shape(rows, columns, 1, 0)?;
        let mut bytes = 0_usize;
        let mut values = Vec::with_capacity(cells);
        for row in area.row_start..=area.row_end {
            for column in area.col_start..=area.col_end {
                let cell = AbsCellKey {
                    sheet: area.sheet,
                    row,
                    column,
                };
                let value = self
                    .formula_at_cell(func, cell)
                    .unwrap_or_else(Value::Error);
                add_text_bytes(&mut bytes, &value)?;
                values.push(value);
            }
        }
        Ok(EvalMatrix::new(rows, columns, values))
    }

    /// The area FORMULATEXT and ISFORMULA read: a reference, the first area
    /// of a union, or the range of `A1#`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "three Ast variants exist only with the analysis feature, so a full list differs by build; the last arm hands every other expression to range_from_ast, which finds no range in a non-reference"
    )]
    fn formula_info_area(
        &self,
        reference: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<CellRange, FormulaError> {
        match reference {
            Ast::Func(Func::Union, areas, _) => {
                self.formula_info_area(areas.first().ok_or(FormulaError::Value)?, at, pass)
            }
            Ast::Func(Func::AnchorArray, anchor, _) => {
                self.formula_info_area(&self.spill_reference(anchor, at.sheet), at, pass)
            }
            Ast::Func(func, call_args, _) if is_runtime_reference(*func) => {
                self.runtime_range(*func, call_args, at.deeper(), pass)
            }
            Ast::InvalidRef | Ast::SheetCell(..) | Ast::SheetRange(..) => Err(FormulaError::Ref),
            expression => {
                range_from_ast(expression, self.name_scope(at.sheet)).ok_or(FormulaError::Value)
            }
        }
    }

    /// `HYPERLINK(link, [friendly])` evaluates to its display value: the
    /// friendly name when given, otherwise the link. An error in the link is
    /// the result even when a friendly name is given, as in Excel.
    fn hyperlink_value(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Value, FormulaError> {
        let (link_ast, friendly) = match arguments {
            [link] => (link, None),
            [link, friendly] => (link, optional_ast(arguments, 1).map(|_| friendly)),
            _ => return Err(FormulaError::Value),
        };

        let link = self.eval_ast(link_ast, sheet, pass, depth + 1);
        if let Value::Error(error) = link {
            return Err(error);
        }

        Ok(match friendly {
            Some(friendly_ast) => self.eval_ast(friendly_ast, sheet, pass, depth + 1),
            None => link,
        })
    }

    /// `CELL(info_type, [reference])` for the info types the engine knows
    /// exactly: `address`, `col`, `contents`, `row` and `type`. Number formats,
    /// widths, colors and file names live in the host, so those types are
    /// `#VALUE!`. Without a reference, CELL describes the formula's own cell,
    /// as `LibreOffice` does; Excel would use the last changed cell instead.
    fn cell_info(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Value, FormulaError> {
        if !(1..=2).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }

        let info_type = match self.eval_ast(&arguments[0], sheet, pass, depth + 1) {
            Value::Text(text) => text,
            Value::Error(error) => return Err(error),
            Value::Number(_) | Value::Bool(_) | Value::Blank => return Err(FormulaError::Value),
        };

        let cell = if let Some(reference) = optional_ast(arguments, 1) {
            self.reference_cell(reference, sheet, pass, depth)?
        } else {
            let (row, column) = current_formula_origin().ok_or(FormulaError::Value)?;
            AbsCellKey { sheet, row, column }
        };

        let contents = |pass: &mut EvalPass<'_>| {
            self.eval_at(
                EvalAt::new(cell.sheet, depth + 1),
                usize_from_u32(cell.row),
                usize_from_u32(cell.column),
                pass,
            )
        };

        match info_type.to_ascii_lowercase().as_str() {
            "address" => {
                let other_sheet =
                    (cell.sheet != sheet).then(|| self.sheet_names[cell.sheet].as_str());
                address_text(
                    usize_from_u32(cell.row),
                    usize_from_u32(cell.column),
                    ABSOLUTE_ADDRESS,
                    true,
                    other_sheet,
                )
                .map(Value::text)
            }
            "row" => Ok(Value::number(f64::from(cell.row) + 1.0)),
            "col" => Ok(Value::number(f64::from(cell.column) + 1.0)),
            "contents" => Ok(contents(pass)),
            "type" => Ok(Value::text(match contents(pass) {
                Value::Blank => "b",
                Value::Text(_) => "l",
                Value::Number(_) | Value::Bool(_) | Value::Error(_) => "v",
            })),
            _ => Err(FormulaError::Value),
        }
    }

    /// ISREF: a cell, range, union or intersection reference, or a call that
    /// returns one (OFFSET, INDIRECT, INDEX, XLOOKUP, IF, CHOOSE, LET, TAKE,
    /// DROP). As in Excel, a 3-D reference and `A1#` are not.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node is a reference only when the area count or the range operator's operand rule finds one; listing the other Ast variants adds nothing"
    )]
    fn is_reference(
        &self,
        value: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> bool {
        match value {
            Ast::SheetSpan(_) | Ast::Func(Func::AnchorArray, ..) => false,
            Ast::Func(Func::Take | Func::Drop, arguments, _) => arguments
                .first()
                .is_some_and(|array| self.is_reference(array, sheet, pass, depth + 1)),
            _ => {
                self.area_count(value, sheet, pass, depth + 1).is_ok()
                    || self
                        .operand_reference(value, EvalAt::new(sheet, depth + 1), pass)
                        .is_ok()
            }
        }
    }

    /// SHEET([value]): the tab position of the formula's sheet, of a
    /// referenced sheet, or of the sheet with a given name. Hidden sheets
    /// count. An unknown name is `#N/A`.
    fn sheet_number(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Value, FormulaError> {
        let target = match arguments {
            [] => sheet,
            [Ast::InvalidRef] => return Err(FormulaError::Ref),
            [Ast::SheetSpan(span)] => *span.sheets.first().ok_or(FormulaError::Ref)?,
            [value] => match range_from_ast(value, self.name_scope(sheet)) {
                Some(range) => range.sheet,
                None => match self.eval_ast(value, sheet, pass, depth + 1) {
                    Value::Error(error) => return Err(error),
                    Value::Text(name) => self.sheet_named(&name).ok_or(FormulaError::Na)?,
                    Value::Number(_) | Value::Bool(_) | Value::Blank => {
                        return Err(FormulaError::Na)
                    }
                },
            },
            _ => return Err(FormulaError::Value),
        };

        self.tab_order()
            .iter()
            .position(|&handle| handle == target)
            .map(|index| Value::number(f64_from_usize(index + 1)))
            .ok_or(FormulaError::Ref)
    }

    /// The live sheet whose name matches `name`, ignoring case as Excel
    /// does.
    fn sheet_named(&self, name: &str) -> Option<SheetHandle> {
        self.sheet_lookup
            .get(&sheet_name_key(name))
            .copied()
            .filter(|&handle| self.is_live(handle))
    }

    /// SHEETS([reference]): every sheet of the workbook, or the sheets a
    /// reference covers. A value that is not a reference is `#REF!`, after
    /// its own error.
    fn sheet_count(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Value, FormulaError> {
        let count = match arguments {
            [] => self.tab_order().len(),
            [Ast::SheetSpan(span)] => span.sheets.len(),
            [value] if self.is_reference(value, sheet, pass, depth) => 1,
            [value] => {
                return match self.eval_ast(value, sheet, pass, depth + 1) {
                    Value::Error(error) => Err(error),
                    Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank => {
                        Err(FormulaError::Ref)
                    }
                };
            }
            _ => return Err(FormulaError::Value),
        };

        Ok(Value::number(f64_from_usize(count)))
    }

    /// `INFO(type_text)`, for the types that do not depend on the program
    /// that runs the workbook: "numfile" is the number of sheets and
    /// "recalc" is "Automatic", since the engine always recalculates.
    /// "memavail", "memused" and "totmem" are `#N/A`, as in current Excel.
    /// "directory", "origin", "osversion", "release" and "system" describe
    /// the desktop program and its window, so they are `#N/A` here. Other
    /// text is `#VALUE!`.
    fn environment_info(
        &self,
        type_text: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Value, FormulaError> {
        let kind = match self.eval_ast(type_text, sheet, pass, depth + 1) {
            Value::Error(error) => return Err(error),
            Value::Text(text) => text.to_ascii_lowercase(),
            Value::Number(_) | Value::Bool(_) | Value::Blank => return Err(FormulaError::Value),
        };

        match kind.as_str() {
            "numfile" => Ok(Value::number(f64_from_usize(self.tab_order().len()))),
            "recalc" => Ok(Value::text("Automatic")),
            "directory" | "origin" | "osversion" | "release" | "system" | "memavail"
            | "memused" | "totmem" => Err(FormulaError::Na),
            _ => Err(FormulaError::Value),
        }
    }
}

/// Whether the formula `ast` in cell `own` may read the value of its own
/// cell. A reference that FORMULATEXT, ISFORMULA, ROW, COLUMN, ROWS,
/// COLUMNS, ISREF or AREAS takes, or that CELL takes for an `address`,
/// `row` or `col`, reads only positions or formulas, so `=FORMULATEXT(A1)`
/// in A1 or `=ROWS(A:A)` in column A is no circular reference (verified in
/// Excel 16.0.20625). A defined name or a LET name may stand for the cell,
/// so either counts as a read.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Ast has variants that exist only with the analysis feature, so a full list differs by build; every other node is checked through its children"
)]
pub(crate) fn reads_own_value(ast: &Ast, own: AbsCellKey) -> bool {
    match ast {
        Ast::Cell(row, column, _) => covers(own, own.sheet, (*row, *column), (*row, *column)),
        Ast::AbsCell(sheet, row, column, _) => {
            covers(own, sheet.handle, (*row, *column), (*row, *column))
        }
        Ast::Range(row_start, col_start, row_end, col_end, _) => covers(
            own,
            own.sheet,
            (*row_start, *col_start),
            (*row_end, *col_end),
        ),
        Ast::AbsRange(sheet, row_start, col_start, row_end, col_end, _) => covers(
            own,
            sheet.handle,
            (*row_start, *col_start),
            (*row_end, *col_end),
        ),
        Ast::Structured(reference) => covers(
            own,
            reference.sheet,
            (reference.row_start, reference.column),
            (reference.row_end, reference.column),
        ),
        Ast::SheetSpan(span) => span.sheets.iter().any(|&sheet| {
            covers(
                own,
                sheet,
                (span.row_start, span.col_start),
                (span.row_end, span.col_end),
            )
        }),
        Ast::DefinedName(..) | Ast::LetName { .. } => true,
        Ast::Func(func, arguments, _) => {
            let position = position_argument(*func, arguments);
            arguments.iter().enumerate().any(|(index, argument)| {
                if Some(index) == position {
                    reference_reads_own_value(argument, own)
                } else {
                    reads_own_value(argument, own)
                }
            })
        }
        _ => ast.any_child(&mut |child| reads_own_value(child, own)),
    }
}

/// [`reads_own_value`] of an argument read only as a position: a reference,
/// a union of them, or OFFSET of one reads no cell value, while OFFSET's
/// other arguments and any other expression do.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Ast has variants that exist only with the analysis feature; every other expression is read for its value"
)]
fn reference_reads_own_value(argument: &Ast, own: AbsCellKey) -> bool {
    match argument {
        Ast::Cell(..)
        | Ast::AbsCell(..)
        | Ast::Range(..)
        | Ast::AbsRange(..)
        | Ast::Structured(_)
        | Ast::SheetSpan(_) => false,
        Ast::Func(Func::Union, references, _) => references
            .iter()
            .any(|reference| reference_reads_own_value(reference, own)),
        Ast::Func(Func::Offset, offset_arguments, _) => {
            offset_arguments.split_first().is_some_and(|(base, moves)| {
                reference_reads_own_value(base, own)
                    || moves.iter().any(|value| reads_own_value(value, own))
            })
        }
        _ => reads_own_value(argument, own),
    }
}

/// Whether the cell or range from `start` to `end` on `sheet` holds `own`.
fn covers(own: AbsCellKey, sheet: SheetHandle, start: (u32, u32), end: (u32, u32)) -> bool {
    sheet == own.sheet
        && (start.0.min(end.0)..=start.0.max(end.0)).contains(&own.row)
        && (start.1.min(end.1)..=start.1.max(end.1)).contains(&own.column)
}

/// The argument of a call of `func` that it reads only as a position.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "only the functions that read a reference's position are listed; every other function reads its arguments' values"
)]
fn position_argument(func: Func, arguments: &[Ast]) -> Option<usize> {
    match func {
        Func::FormulaText
        | Func::IsFormula
        | Func::Row
        | Func::Column
        | Func::Rows
        | Func::Columns
        | Func::IsRef
        | Func::Areas => Some(0),
        Func::Cell => match arguments.first() {
            Some(Ast::Str(info_type))
                if ["address", "row", "col"]
                    .iter()
                    .any(|name| info_type.eq_ignore_ascii_case(name)) =>
            {
                Some(1)
            }
            _ => None,
        },
        _ => None,
    }
}

/// The number Excel gives an error in ERROR.TYPE and orders errors by in
/// lookups; `None` for an error Excel does not number.
pub(super) const fn error_number(error: FormulaError) -> Option<u8> {
    match error {
        FormulaError::Null => Some(1),
        FormulaError::DivZero => Some(2),
        FormulaError::Value => Some(3),
        FormulaError::Ref => Some(4),
        FormulaError::Name => Some(5),
        FormulaError::Num => Some(6),
        FormulaError::Na => Some(7),
        FormulaError::Loading => Some(8),
        FormulaError::Spill => Some(9),
        FormulaError::Calc => Some(14),
        FormulaError::Busy | FormulaError::Circular => None,
    }
}

/// ERROR.TYPE and ISNONTEXT read error values instead of passing them on.
/// ERROR.TYPE numbers errors as Excel does; a value that is not an error,
/// or an error Excel does not number, is `#N/A`.
fn value_information(func: Func, value: Value) -> Value {
    if func == Func::IsNonText {
        return Value::Bool(!matches!(value, Value::Text(_)));
    }

    let number = match value {
        Value::Error(error) => error_number(error),
        Value::Text(text) if super::text::is_long_text(&text) => error_number(FormulaError::Value),
        Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank => None,
    };

    number.map_or(Value::Error(FormulaError::Na), |code| {
        Value::Number(f64::from(code))
    })
}

impl CellStore {
    /// The `IS*` tests, `TYPE`, `N`, `T`, and the cell information functions.
    #[inline(never)]
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "callers pass only the functions matched here; listing the 200 other Func variants adds nothing"
    )]
    #[expect(
        clippy::cognitive_complexity,
        reason = "one flat match over the IS functions, TYPE, N and T; moving N and T's top-left read out would need a sixth argument"
    )]
    pub(super) fn eval_information_family(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        let EvalAt { sheet, depth } = at;
        if matches!(
            func,
            Func::IsBlank
                | Func::IsNumber
                | Func::IsText
                | Func::IsLogical
                | Func::IsError
                | Func::IsErr
                | Func::IsNa
                | Func::Type
                | Func::ToNumber
                | Func::ToText
        ) {
            if arguments.len() != 1 {
                return Value::Error(FormulaError::Value);
            }
            // TYPE of a range or of any expression that makes an array is 64,
            // as Excel gives for `=TYPE(ABS(C1:C2))` (verified in Excel 16.0.20625).
            if func == Func::Type
                && super::array::produces_array_with(&arguments[0], || {
                    pass.shapes(self.name_scope(sheet))
                })
            {
                return Value::Number(64.0);
            }
            // N and T take a reference: given a range they read its top-left
            // cell, as Excel does (`=SUM(N(A1:A3))` is A1's number).
            let top_left = matches!(func, Func::ToNumber | Func::ToText)
                .then(|| self.top_left_value(&arguments[0], sheet, pass, depth))
                .flatten();
            let value =
                top_left.unwrap_or_else(|| self.eval_ast(&arguments[0], sheet, pass, depth + 1));
            return match func {
                Func::IsBlank => Value::Bool(matches!(value, Value::Blank)),
                Func::IsNumber => Value::Bool(matches!(value, Value::Number(_))),
                Func::IsText => Value::Bool(matches!(value, Value::Text(_))),
                Func::IsLogical => Value::Bool(matches!(value, Value::Bool(_))),
                Func::IsError => Value::Bool(matches!(value, Value::Error(_))),
                Func::IsErr => Value::Bool(matches!(
                    value,
                    Value::Error(error) if error != FormulaError::Na
                )),
                Func::IsNa => Value::Bool(value == Value::Error(FormulaError::Na)),
                Func::Type => Value::number(match value {
                    Value::Number(_) | Value::Blank => 1.0,
                    Value::Text(text) if super::text::is_long_text(&text) => 64.0,
                    Value::Text(_) => 2.0,
                    Value::Bool(_) => 4.0,
                    Value::Error(_) => 16.0,
                }),
                Func::ToNumber => match value {
                    Value::Number(number) => Value::number(number),
                    Value::Bool(flag) => Value::number(if flag { 1.0 } else { 0.0 }),
                    Value::Error(error) => Value::Error(error),
                    Value::Text(text) if super::text::is_long_text(&text) => {
                        Value::Error(FormulaError::Value)
                    }
                    Value::Text(_) | Value::Blank => Value::Number(0.0),
                },
                Func::ToText => match value {
                    Value::Text(text) if super::text::is_long_text(&text) => {
                        Value::Error(FormulaError::Value)
                    }
                    Value::Text(text) => Value::Text(text),
                    Value::Error(error) => Value::Error(error),
                    Value::Number(_) | Value::Bool(_) | Value::Blank => Value::text(""),
                },
                _ => unreachable!(),
            };
        }
        self.eval_info_func(func, arguments, at.deeper(), pass)
    }

    /// The value of the top-left cell of `arg` when it is a range reference.
    fn top_left_value(
        &self,
        argument: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Option<Value> {
        let range = range_from_ast(argument, self.name_scope(sheet))?;
        Some(self.eval_at(
            EvalAt::new(range.sheet, depth + 1),
            usize_from_u32(range.row_start),
            usize_from_u32(range.col_start),
            pass,
        ))
    }
}
