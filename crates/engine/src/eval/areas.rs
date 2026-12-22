//! Multi-area references: unions `(A1,C3)`, intersections `A1:C3 B2:D4` and
//! 3-D references `Sheet1:Sheet3!A1`; and the implicit intersection `@A1:A9`
//! of one reference with the formula's row or column.
//!
//! An intersection of single-area references is itself a single area, so
//! `range_from_ast` resolves it and every range consumer accepts it. Unions
//! and 3-D references have several areas: the aggregate functions read them
//! area by area here, INDEX picks one area of a union, AREAS counts areas, and
//! every other position gives `#VALUE!`, as a union does in Excel. A defined
//! name whose formula is a union (`Data!$A$1,Data!$A$3`) reads as that union.

use crate::calc::{Ast, Func, NameId, SheetSpanRef};
use crate::sheet_handle::SheetHandle;
use crate::store::names::{NameFacts, NameScope};
use crate::store::CellStore;
use crate::types::{CellRange, FormulaError, FormulaResult, Value, FORMULA_RECURSION_LIMIT};

use super::functions::FuncAccumulator;
use super::lookup::positive_index;
use super::matrix::{intersection_range, range_from_ast, EvalMatrix};
use super::place::{current_formula_origin, placed_range};
use super::reference::is_runtime_reference;
use super::shape::Extent;
use super::{EvalAt, EvalPass};

/// One range of a multi-area reference and the depth to read it at, or the
/// error of a part that can't be read.
pub(super) type AreaRange = Result<(CellRange, usize), FormulaError>;

/// The area that INDEX reads.
#[cfg_attr(
    target_arch = "wasm32",
    expect(
        variant_size_differences,
        reason = "a 16-byte stack value per INDEX call; boxing the range would allocate on every call"
    )
)]
pub(super) enum IndexArea<'a> {
    /// A reference, resolved for the cell being evaluated.
    Range(CellRange),
    /// An expression that is no reference, such as an array.
    Expression(&'a Ast),
}

/// Whether the functions that read a union or a 3-D reference read `arg`
/// area by area: it is one, or a name whose formula is a union.
#[inline]
pub(super) fn has_areas(argument: &Ast, names: NameScope<'_>) -> bool {
    if let Ast::DefinedName(id, _) = argument {
        return is_union_name(*id, names);
    }
    matches!(argument, Ast::Func(Func::Union, ..) | Ast::SheetSpan(_))
}

/// Whether the name `id` holds a union of areas for the formula's sheet.
#[inline]
fn is_union_name(id: NameId, names: NameScope<'_>) -> bool {
    names.facts(id).has(NameFacts::UNION)
}

/// The functions that Excel lets read a 3-D reference.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other function refuses a 3-D reference; listing them all would only repeat the registry"
)]
const fn accepts_sheet_span(func: Func) -> bool {
    match func {
        Func::Sum
        | Func::Average
        | Func::Count
        | Func::CountA
        | Func::Max
        | Func::Min
        | Func::Product
        | Func::StdevS
        | Func::StdevP
        | Func::VarS
        | Func::VarP
        | Func::AverageA
        | Func::MaxA
        | Func::MinA
        | Func::StdevA
        | Func::StdevPA
        | Func::VarA
        | Func::VarPA => true,
        Func::Analysis(id) => super::analysis::accepts_sheet_span(id),
        _ => false,
    }
}

/// The functions that read a union as one list of values. Functions that pair
/// cells by position, such as SUMPRODUCT and CORREL, need one range, so a
/// union there is `#VALUE!`, as in Excel.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other function follows its 3-D reference rule; listing them all would only repeat the registry"
)]
const fn accepts_union(func: Func) -> bool {
    match func {
        Func::Small
        | Func::Large
        | Func::RankEq
        | Func::Median
        | Func::ModeSngl
        | Func::PercentileInc
        | Func::QuartileInc
        | Func::GeoMean => true,
        Func::Analysis(id) => super::analysis::accepts_union(id),
        _ => accepts_sheet_span(func),
    }
}

/// The cell of `range` that implicit intersection reads for a formula at
/// `origin`: on each axis the range spans, the formula's row or column, which
/// must lie inside it. `None` gives `#VALUE!`, as in Excel.
pub(super) fn intersected_cell(range: CellRange, origin: Option<(u32, u32)>) -> Option<(u32, u32)> {
    let axis = |start: u32, end: u32, formula: Option<u32>| {
        if start == end {
            Some(start)
        } else {
            formula.filter(|at| (start..=end).contains(at))
        }
    };

    let row = axis(range.row_start, range.row_end, origin.map(|(row, _)| row))?;
    let column = axis(
        range.col_start,
        range.col_end,
        origin.map(|(_, column)| column),
    )?;
    Some((row, column))
}

impl CellStore {
    /// A value position reads a one-cell intersection as that cell. A larger
    /// intersection is `#VALUE!` there, as a written range is.
    pub(super) fn eval_intersection(
        &self,
        operands: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Value {
        match intersection_range(operands, self.name_scope(sheet)) {
            Ok(range) if range.row_start == range.row_end && range.col_start == range.col_end => {
                self.eval_at(
                    EvalAt::new(range.sheet, depth + 1),
                    range.row_start as usize,
                    range.col_start as usize,
                    pass,
                )
            }
            Ok(_) => Value::Error(FormulaError::Value),
            Err(error) => Value::Error(error),
        }
    }

    /// `@operand`, Excel's implicit intersection operator ([implicit
    /// intersection](https://support.microsoft.com/en-us/office/implicit-intersection-operator-ce3be07b-0101-4450-a24e-c1c999be2b34)):
    /// a reference reads its cell in the formula's row or column, an array
    /// its top-left value, and a single value is itself.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node is a written reference or a value, which range_from_ast tells apart"
    )]
    pub(super) fn eval_implicit_intersection(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Value {
        let [operand] = arguments else {
            return Value::Error(FormulaError::Value);
        };

        let reference = match operand {
            Ast::Func(func, call_args, _) if is_runtime_reference(*func) => {
                match self.runtime_range(*func, call_args, EvalAt::new(sheet, depth + 1), pass) {
                    Ok(range) => Some(range),
                    Err(error) => return Value::Error(error),
                }
            }
            Ast::Func(Func::AnchorArray, anchor, _) => {
                range_from_ast(&self.spill_reference(anchor, sheet), self.name_scope(sheet))
            }
            _ => range_from_ast(operand, self.name_scope(sheet)),
        };
        if let Some(range) = reference {
            return match intersected_cell(range, current_formula_origin()) {
                Some((row, column)) => self.eval_at(
                    EvalAt::new(range.sheet, depth + 1),
                    row as usize,
                    column as usize,
                    pass,
                ),
                None => Value::Error(FormulaError::Value),
            };
        }

        match self.eval_dynamic_array(operand, sheet, pass, depth + 1) {
            Some(result) => result.map_or_else(Value::Error, EvalMatrix::into_first),
            None => self.eval_ast(operand, sheet, pass, depth + 1),
        }
    }

    pub(super) fn eval_areas(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Value {
        let [reference] = arguments else {
            return Value::Error(FormulaError::Value);
        };
        match self.area_count(reference, sheet, pass, depth + 1) {
            Ok(count) => Value::number(count as f64),
            Err(error) => Value::Error(error),
        }
    }

    pub(super) fn area_count(
        &self,
        reference: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<usize, FormulaError> {
        if depth > FORMULA_RECURSION_LIMIT {
            return Err(FormulaError::Num);
        }

        match reference {
            Ast::Func(Func::Union, areas, _) => {
                let mut count = 0;
                for area in areas {
                    count += self.area_count(area, sheet, pass, depth + 1)?;
                }
                Ok(count)
            }
            Ast::DefinedName(id, _) if is_union_name(*id, self.name_scope(sheet)) => self
                .name_scope(sheet)
                .read(*id)
                .with_formula(|formula| self.area_count(formula, sheet, pass, depth + 1))
                .unwrap_or(Err(FormulaError::Value)),
            Ast::Func(Func::Intersect, operands, _) => {
                intersection_range(operands, self.name_scope(sheet)).map(|_| 1)
            }
            // Inside LET and LAMBDA these calls are still unresolved here.
            Ast::Func(func, arguments, _) if is_runtime_reference(*func) => self
                .runtime_range(*func, arguments, EvalAt::new(sheet, depth + 1), pass)
                .map(|_| 1),
            Ast::InvalidRef => Err(FormulaError::Ref),
            other @ (Ast::Num(_)
            | Ast::Str(_)
            | Ast::Bool(_)
            | Ast::Error(_)
            | Ast::Missing
            | Ast::Name(_)
            | Ast::DefinedName(..)
            | Ast::UnresolvedStructured(_)
            | Ast::Structured(_)
            | Ast::Cell(..)
            | Ast::SheetCell(..)
            | Ast::AbsCell(..)
            | Ast::Range(..)
            | Ast::SheetRange(..)
            | Ast::AbsRange(..)
            | Ast::SheetSpan(_)
            | Ast::Func(..)
            | Ast::UnknownFunc(..)
            | Ast::Bin(..)
            | Ast::Cmp(..)
            | Ast::Neg(..)
            | Ast::Pos(..)
            | Ast::Percent(..)
            | Ast::LetSlot { .. }
            | Ast::LetName { .. }
            | Ast::Array { .. }) => range_from_ast(other, self.name_scope(sheet))
                .map(|_| 1)
                .ok_or(FormulaError::Value),
            other @ (Ast::Parameter { .. } | Ast::Lambda(_) | Ast::RegexPattern(_)) => {
                range_from_ast(other, self.name_scope(sheet))
                    .map(|_| 1)
                    .ok_or(FormulaError::Value)
            }
        }
    }

    /// Pushes every cell of `areas`, the ranges of a union or 3-D reference as
    /// [`Self::area_ranges`] lists them, as one argument of an aggregate
    /// function, area by area. Its shape is one column of all those cells,
    /// since the areas need not line up.
    pub(super) fn eval_area_values(
        &self,
        areas: Vec<AreaRange>,
        pass: &mut EvalPass<'_>,
        values: &mut FuncAccumulator,
    ) -> FormulaResult<Extent> {
        let start = values.len();
        for area in areas {
            let (range, range_depth) = area?;
            self.eval_range_values(range, pass, range_depth, values)?;
        }

        let cells = values.len() - start;
        if cells == 0 {
            // Every sheet of the span is smaller than the range. One blank
            // keeps the argument, and the aggregates skip blank cells.
            values.push_range(Value::Blank)?;
            return Ok(Extent::CELL);
        }
        Ok(Extent {
            rows: cells,
            columns: 1,
        })
    }

    /// [`Self::area_ranges`] of each part of a union, in order, up to and
    /// including the first error.
    fn union_area_ranges(
        &self,
        func: Func,
        areas: &[Ast],
        sheet: SheetHandle,
        depth: usize,
    ) -> Vec<AreaRange> {
        let mut ranges = Vec::new();
        for area in areas {
            if let Some(range) = range_from_ast(area, self.name_scope(sheet)) {
                ranges.push(Ok((range, depth + 1)));
                continue;
            }

            ranges.extend(self.area_ranges(func, area, sheet, depth + 1));
            if ranges.last().is_some_and(Result::is_err) {
                break;
            }
        }
        ranges
    }

    /// The ranges of a union or 3-D reference that `func` reads, in order,
    /// each with the depth to read it at. A part that `func` can't read ends
    /// the list with its error, so the ranges before it are still read first.
    pub(super) fn area_ranges(
        &self,
        func: Func,
        reference: &Ast,
        sheet: SheetHandle,
        depth: usize,
    ) -> Vec<AreaRange> {
        if depth > FORMULA_RECURSION_LIMIT {
            return vec![Err(FormulaError::Num)];
        }

        match reference {
            Ast::Func(Func::Union, areas, _) if accepts_union(func) => {
                self.union_area_ranges(func, areas, sheet, depth)
            }
            Ast::SheetSpan(span) if accepts_sheet_span(func) => self.sheet_span_ranges(span, depth),
            Ast::DefinedName(id, _) => self.name_area_ranges(func, *id, sheet, depth),
            Ast::Func(Func::Intersect, operands, _) => {
                vec![Err(intersection_range(operands, self.name_scope(sheet))
                    .err()
                    .unwrap_or(FormulaError::Value))]
            }
            Ast::InvalidRef => vec![Err(FormulaError::Ref)],
            Ast::Num(_)
            | Ast::Str(_)
            | Ast::Bool(_)
            | Ast::Error(_)
            | Ast::Missing
            | Ast::Name(_)
            | Ast::UnresolvedStructured(_)
            | Ast::Structured(_)
            | Ast::Cell(..)
            | Ast::SheetCell(..)
            | Ast::AbsCell(..)
            | Ast::Range(..)
            | Ast::SheetRange(..)
            | Ast::AbsRange(..)
            | Ast::SheetSpan(_)
            | Ast::Func(..)
            | Ast::UnknownFunc(..)
            | Ast::Bin(..)
            | Ast::Cmp(..)
            | Ast::Neg(..)
            | Ast::Pos(..)
            | Ast::Percent(..)
            | Ast::LetSlot { .. }
            | Ast::LetName { .. }
            | Ast::Array { .. } => vec![Err(FormulaError::Value)],
            Ast::Parameter { .. } | Ast::Lambda(_) | Ast::RegexPattern(_) => {
                vec![Err(FormulaError::Value)]
            }
        }
    }

    /// The ranges of the union that the name `id` holds, as
    /// [`Self::area_ranges`] reads them, for the cell being evaluated. A name
    /// that holds no formula ends the list with its error.
    #[cold]
    #[inline(never)]
    fn name_area_ranges(
        &self,
        func: Func,
        id: NameId,
        sheet: SheetHandle,
        depth: usize,
    ) -> Vec<AreaRange> {
        let read = self.name_scope(sheet).read(id);
        read.with_formula(|formula| self.area_ranges(func, formula, sheet, depth + 1))
            .unwrap_or_else(|| vec![Err(read.error().unwrap_or(FormulaError::Value))])
    }

    /// The range of a 3-D reference on each of its sheets, each with the
    /// depth to read it at.
    fn sheet_span_ranges(&self, span: &SheetSpanRef, depth: usize) -> Vec<AreaRange> {
        let placed = placed_range(
            SheetHandle::from_raw(0),
            (span.row_start, span.col_start),
            (span.row_end, span.col_end),
            span.flags,
        );
        span.sheets
            .iter()
            .filter(|&&handle| {
                // Sheets here have their own sizes, unlike Excel's fixed
                // grid: cells beyond a smaller sheet are blank, so they
                // add nothing instead of turning the span into #REF!.
                self.sheets.get(handle.index()).is_some_and(|data| {
                    (placed.row_start as usize) < data.cells.row_count()
                        && (placed.col_start as usize) < data.cells.n_cols()
                })
            })
            .map(|&handle| {
                Ok((
                    CellRange {
                        sheet: handle,
                        ..placed
                    },
                    depth + 1,
                ))
            })
            .collect()
    }

    /// The area that INDEX reads: area `area_num` (from 1, default 1) of a
    /// union or of a name that holds one, or the reference itself, which
    /// has only area 1.
    pub(super) fn index_area<'a>(
        &self,
        reference: &'a Ast,
        area_num: Option<&Ast>,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<IndexArea<'a>, FormulaError> {
        let EvalAt { sheet, depth } = at;
        let index = match area_num {
            None | Some(Ast::Missing) => 0,
            Some(area_ast) => positive_index(&self.eval_ast(area_ast, sheet, pass, depth + 1))?,
        };
        self.area_at(reference, index, sheet, depth)
    }

    /// Area `index` (from 0) of `reference`, as [`Self::index_area`] reads it.
    fn area_at<'a>(
        &self,
        reference: &'a Ast,
        index: usize,
        sheet: SheetHandle,
        depth: usize,
    ) -> Result<IndexArea<'a>, FormulaError> {
        if depth > FORMULA_RECURSION_LIMIT {
            return Err(FormulaError::Num);
        }

        let names = self.name_scope(sheet);
        let area = match reference {
            Ast::Func(Func::Union, areas, _) => areas.get(index).ok_or(FormulaError::Ref)?,
            Ast::DefinedName(id, _) if is_union_name(*id, names) => {
                return self.name_area_at(*id, index, sheet, depth);
            }
            _ if index == 0 => reference,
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
            | Ast::SheetCell(..)
            | Ast::AbsCell(..)
            | Ast::Range(..)
            | Ast::SheetRange(..)
            | Ast::AbsRange(..)
            | Ast::SheetSpan(_)
            | Ast::InvalidRef
            | Ast::Func(..)
            | Ast::UnknownFunc(..)
            | Ast::Bin(..)
            | Ast::Cmp(..)
            | Ast::Neg(..)
            | Ast::Pos(..)
            | Ast::Percent(..)
            | Ast::LetSlot { .. }
            | Ast::LetName { .. }
            | Ast::Array { .. } => return Err(FormulaError::Ref),
            Ast::Parameter { .. } | Ast::Lambda(_) | Ast::RegexPattern(_) => {
                return Err(FormulaError::Ref)
            }
        };
        Ok(range_from_ast(area, names).map_or(IndexArea::Expression(area), IndexArea::Range))
    }

    /// Area `index` of the union that the name `id` holds, resolved for the
    /// cell being evaluated. An area that is no reference is `#VALUE!`.
    #[cold]
    #[inline(never)]
    fn name_area_at(
        &self,
        id: NameId,
        index: usize,
        sheet: SheetHandle,
        depth: usize,
    ) -> Result<IndexArea<'static>, FormulaError> {
        let read = self.name_scope(sheet).read(id);
        read.with_formula(
            |formula| match self.area_at(formula, index, sheet, depth + 1)? {
                IndexArea::Range(range) => Ok(IndexArea::Range(range)),
                IndexArea::Expression(_) => Err(FormulaError::Value),
            },
        )
        .unwrap_or(Err(FormulaError::Value))
    }
}
