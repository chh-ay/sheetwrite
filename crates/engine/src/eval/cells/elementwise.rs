//! A calculation done for each element of several arrays: operators, `IF` and
//! its relatives, and functions that take one value but got a list.

use std::cell::Cell;

use crate::convert::flush_subnormal;
use crate::types::{FormulaError, FormulaResult, Value};

use super::super::matrix::{EvalMatrix, SPILL_MAX_CELLS, SPILL_MAX_COLS};
use super::super::shape::Extent;
use super::column::ColumnValues;
use super::short::ShortValues;
use super::{
    Cells, CellsBuilder, ColumnRows, Rows, RowsOfColumn, Run, TailRow, BLOCK_ROWS, SHORT_CELLS,
};

/// Outside a smaller array there is no value.
const OUTSIDE: Value = Value::Error(FormulaError::Na);

/// An operand of a calculation for each element.
#[derive(Clone, Copy)]
pub(in crate::eval) enum Source<'c> {
    /// The same in every element.
    Value(&'c Value),
    Cells(&'c Cells<'c>),
}

impl Source<'_> {
    pub(in crate::eval) const fn size(self) -> Extent {
        match self {
            Self::Value(_) => Extent::CELL,
            Self::Cells(cells) => cells.size(),
        }
    }
}

/// What one operand shows in rows that lie next to each other.
#[derive(Clone, Copy)]
struct Part<'c> {
    rows: Option<Rows<'c>>,
    /// One row stands for all of them.
    is_one_row: bool,
    columns: usize,
}

impl<'c> Source<'c> {
    /// A copy in blocks of a short array with several rows.
    fn in_blocks(&self) -> Option<Cells<'static>> {
        match self {
            Self::Cells(cells) if cells.size().rows > 1 => {
                let values = cells.short_values()?;
                Some(Cells::blocks_of(cells.size(), &mut values.iter().cloned()))
            }
            Self::Cells(_) | Self::Value(_) => None,
        }
    }
    /// The operand's one element at `row` and `column` of the result.
    #[inline]
    fn element(self, row: usize, column: usize) -> Element<'c> {
        let cells = match self {
            Self::Value(value) => {
                return Element::one(RowsOfColumn::Cells(ColumnRows::Same(value)))
            }
            Self::Cells(cells) => cells,
        };
        let Extent { rows, columns } = cells.size();
        let own_row = if rows == 1 { 0 } else { row };
        let own_column = if columns == 1 { 0 } else { column };
        if own_row >= rows || own_column >= columns {
            return Element::OUTSIDE;
        }

        Element::one(match cells.short_values() {
            Some(values) => {
                RowsOfColumn::Cells(ColumnRows::Same(&values[own_row * columns + own_column]))
            }
            None => cells.run_from(own_row).rows.column(own_column),
        })
    }
    /// What the operand shows in a result with `left` more rows from `row` on,
    /// and for how many of them. One row repeats down and one column across; an
    /// array that is smaller in another way ends, and `#N/A` follows.
    fn part_from(self, row: usize, left: usize) -> (Part<'c>, usize) {
        let cells = match self {
            Self::Cells(cells) => cells,
            Self::Value(value) => {
                let part = Part {
                    rows: Some(Rows::Same(std::slice::from_ref(value))),
                    is_one_row: true,
                    columns: 1,
                };
                return (part, left);
            }
        };
        let Extent { rows, columns } = cells.size();
        if rows == 1 {
            return (Part::of(cells.run_from(0), columns, true), left);
        }
        if row >= rows {
            let outside = Part {
                rows: None,
                is_one_row: true,
                columns,
            };
            return (outside, left);
        }

        let run = cells.run_from(row);
        let is_one_row = matches!(run.rows, Rows::Empty | Rows::Same(_));
        (Part::of(run, columns, is_one_row), run.count)
    }
}

impl<'c> Part<'c> {
    const fn of(run: Run<'c>, columns: usize, is_one_row: bool) -> Self {
        Self {
            rows: Some(run.rows),
            is_one_row,
            columns,
        }
    }

    /// Whether these rows may give the same result, unless a number that counts
    /// up is read.
    const fn may_repeat(self) -> bool {
        self.is_one_row || matches!(self.rows, Some(Rows::Counting(_)))
    }

    /// How many columns of a result with `columns` may differ. The last of them
    /// stands for the others.
    fn distinct_columns(self, columns: usize) -> usize {
        if self.columns == 1 {
            return 1;
        }

        let held = match self.rows {
            Some(rows) => rows.distinct_columns(),
            None => 1,
        };
        let is_outside_after = self.columns < columns;
        if is_outside_after {
            self.columns + 1
        } else {
            held.min(columns)
        }
    }

    /// Column `index` of the result as this operand shows it.
    fn column(self, index: usize) -> Element<'c> {
        let column = if self.columns == 1 { 0 } else { index };
        match self.rows {
            Some(rows) if column < self.columns => Element {
                rows: rows.column(column),
                is_one_row: self.is_one_row,
                is_outside: false,
            },
            _ => Element::OUTSIDE,
        }
    }
}

/// One column of an operand, in rows that lie next to each other.
#[derive(Clone, Copy)]
pub(in crate::eval) struct Element<'c> {
    rows: RowsOfColumn<'c>,
    is_one_row: bool,
    /// The operand is smaller than the result and has nothing here. Read as a
    /// value it is `#N/A`.
    is_outside: bool,
}

/// One column of an operand that holds only numbers.
#[derive(Clone, Copy)]
enum Numbers<'c> {
    Each(&'c [u64]),
    Same(f64),
}

impl Numbers<'_> {
    #[inline]
    const fn at(self, row: usize) -> f64 {
        match self {
            Self::Each(payloads) => flush_subnormal(f64::from_bits(payloads[row])),
            Self::Same(number) => number,
        }
    }
}

impl<'c> Element<'c> {
    const OUTSIDE: Self = Self {
        is_outside: true,
        ..Self::one(RowsOfColumn::Cells(ColumnRows::Same(&OUTSIDE)))
    };

    /// `value` in every row, or a place outside the operand.
    #[inline]
    fn shown(value: Option<&'c Value>) -> Self {
        value.map_or(Self::OUTSIDE, |held| {
            Self::one(RowsOfColumn::Cells(ColumnRows::Same(held)))
        })
    }

    /// The first of `rows`, wherever the result is.
    const fn one(rows: RowsOfColumn<'c>) -> Self {
        Self {
            rows,
            is_one_row: true,
            is_outside: false,
        }
    }
    fn numbers(self, reads_booleans: bool) -> Option<Numbers<'c>> {
        match self.rows {
            RowsOfColumn::Cells(ColumnRows::Each(values)) if !self.is_one_row => {
                values.numbers(reads_booleans).map(Numbers::Each)
            }
            RowsOfColumn::Cells(ColumnRows::Same(Value::Number(number))) if number.is_finite() => {
                Some(Numbers::Same(*number))
            }
            RowsOfColumn::Cells(ColumnRows::Same(Value::Bool(is_true))) if reads_booleans => {
                Some(Numbers::Same(f64::from(u8::from(*is_true))))
            }
            RowsOfColumn::Cells(_) | RowsOfColumn::Counting(_) => None,
        }
    }
}

/// A shorter way to calculate where both operands are numbers. It gives what the
/// calculation gives for any two values.
#[derive(Clone, Copy)]
pub(in crate::eval) struct OfNumbers<F> {
    pub(in crate::eval) apply: F,
    /// Whether `TRUE` and `FALSE` count as 1 and 0.
    pub(in crate::eval) reads_booleans: bool,
}

/// [`OfNumbers`] for any operator, so that only its loop over numbers is
/// compiled once for each.
pub(in crate::eval) trait NumberRule {
    /// The first `count` results of two columns, or `None` when one of them
    /// holds something else than numbers.
    fn column(&self, columns: &[Element<'_>], count: usize) -> Option<ColumnValues>;

    /// Overwrites each of `values`, `columns` in a row, with the result of itself
    /// and its value in `other`; `pair` calculates those that aren't both numbers.
    fn in_place(
        &self,
        values: &mut [Value],
        columns: usize,
        other: OtherOperand<'_>,
        pair: PairRule<'_>,
    );
}

impl<F: Fn(f64, f64) -> Value> NumberRule for OfNumbers<F> {
    fn column(&self, columns: &[Element<'_>], count: usize) -> Option<ColumnValues> {
        let (left, right) = number_pair(columns, self.reads_booleans)?;
        let mut values = ColumnValues::with_capacity(count);
        for row in 0..count {
            values.push((self.apply)(left.at(row), right.at(row)));
        }
        Some(values)
    }

    fn in_place(
        &self,
        values: &mut [Value],
        columns: usize,
        other: OtherOperand<'_>,
        pair: PairRule<'_>,
    ) {
        let number_of = |value: &Value| match value {
            Value::Number(number) if number.is_finite() => Some(*number),
            Value::Bool(is_true) if self.reads_booleans => Some(f64::from(u8::from(*is_true))),
            Value::Number(_) | Value::Bool(_) | Value::Text(_) | Value::Blank | Value::Error(_) => {
                None
            }
        };

        let result = |own: &Value, other_value: &Value| {
            let (left, right) = if other.is_right {
                (own, other_value)
            } else {
                (other_value, own)
            };
            match (number_of(left), number_of(right)) {
                (Some(left_number), Some(right_number)) => (self.apply)(left_number, right_number),
                (None, _) | (_, None) => pair(left, right),
            }
        };

        for (row, in_row) in values.chunks_exact_mut(columns).enumerate() {
            for (column, value) in in_row.iter_mut().enumerate() {
                *value = result(value, other.values.value(row, column));
            }
        }
    }
}

/// The result of an operator for its left and its right value.
pub(in crate::eval) type PairRule<'p> = &'p dyn Fn(&Value, &Value) -> Value;

/// The operand that a result doesn't overwrite.
#[derive(Clone, Copy)]
pub(in crate::eval) struct OtherOperand<'c> {
    pub(in crate::eval) values: ShortOperand<'c>,
    pub(in crate::eval) is_right: bool,
}

/// A short operand, read in the order of a result that may be larger.
#[derive(Clone, Copy)]
pub(in crate::eval) struct ShortOperand<'c> {
    values: &'c [Value],
    size: Extent,
}

impl<'c> ShortOperand<'c> {
    /// `None` for an array that isn't short.
    #[inline]
    pub(in crate::eval) fn of(source: Source<'c>) -> Option<Self> {
        let values = match source {
            Source::Value(value) => std::slice::from_ref(value),
            Source::Cells(cells) => cells.short_values()?,
        };
        Some(Self {
            values,
            size: source.size(),
        })
    }

    pub(in crate::eval) const fn size(self) -> Extent {
        self.size
    }

    /// The operand's values in a result of `size`.
    pub(in crate::eval) fn stretched(self, size: Extent) -> Cells<'static> {
        let mut all = Vec::with_capacity(size.cells());
        for row in 0..size.rows {
            all.extend((0..size.columns).map(|column| self.value(row, column).clone()));
        }
        Cells::from_rows(size, all)
    }

    #[inline]
    fn value(self, row: usize, column: usize) -> &'c Value {
        self.at(row, column).unwrap_or(&OUTSIDE)
    }

    /// Whether the operand has a value for each cell of a result of `size`.
    pub(in crate::eval) const fn covers(self, size: Extent) -> bool {
        (self.size.rows == 1 || self.size.rows == size.rows)
            && (self.size.columns == 1 || self.size.columns == size.columns)
    }

    /// One row or column repeats; outside a smaller array there is no value.
    #[inline]
    const fn at(self, row: usize, column: usize) -> Option<&'c Value> {
        let Extent { rows, columns } = self.size;
        let own_row = if rows == 1 { 0 } else { row };
        let own_column = if columns == 1 { 0 } else { column };
        if own_row < rows && own_column < columns {
            Some(&self.values[own_row * columns + own_column])
        } else {
            None
        }
    }
}

/// The array of up to [`SHORT_CELLS`] with the value `at` each row and column.
#[inline]
fn short_cells(
    size: Extent,
    mut at: impl FnMut(usize, usize) -> FormulaResult<Value>,
) -> FormulaResult<Cells<'static>> {
    if size.cells() == 1 {
        return Ok(Cells::short(size, ShortValues::One(at(0, 0)?)));
    }

    let mut values = Vec::with_capacity(size.cells());
    for row in 0..size.rows {
        for column in 0..size.columns {
            values.push(at(row, column)?);
        }
    }
    Ok(Cells::short(size, values.into()))
}

fn number_pair<'c>(
    elements: &[Element<'c>],
    reads_booleans: bool,
) -> Option<(Numbers<'c>, Numbers<'c>)> {
    let [left, right] = elements else {
        return None;
    };
    Some((
        left.numbers(reads_booleans)?,
        right.numbers(reads_booleans)?,
    ))
}

/// The operands' values at one place of the result, each read when it is asked for.
pub(in crate::eval) enum Elements<'e, 'c> {
    Short {
        operands: &'e [ShortOperand<'c>],
        row: usize,
        column: usize,
    },
    Rows {
        columns: &'e [Element<'c>],
        row: usize,
        /// Whether a number was read that is another one in each row.
        has_read_count: &'e Cell<bool>,
    },
}

impl Elements<'_, '_> {
    /// The value of operand `index`; empty for one that wasn't given.
    #[inline]
    pub(in crate::eval) fn value(&self, index: usize) -> Value {
        match *self {
            Self::Short {
                operands,
                row,
                column,
            } => operands
                .get(index)
                .map_or(Value::Blank, |operand| operand.value(row, column).clone()),
            Self::Rows {
                columns,
                row,
                has_read_count,
            } => {
                let Some(&Element {
                    rows, is_one_row, ..
                }) = columns.get(index)
                else {
                    return Value::Blank;
                };
                if matches!(rows, RowsOfColumn::Counting(_)) && !is_one_row {
                    has_read_count.set(true);
                }

                rows.value(if is_one_row { 0 } else { row })
            }
        }
    }

    /// Whether an operand is smaller than the result and has nothing here.
    pub(in crate::eval) fn has_outside(&self) -> bool {
        match *self {
            Self::Short {
                operands,
                row,
                column,
            } => operands
                .iter()
                .any(|operand| operand.at(row, column).is_none()),
            Self::Rows { columns, .. } => columns.iter().any(|element| element.is_outside),
        }
    }

    /// Whether operand `index` is a number that counts up from row to row.
    /// What doesn't read it is the same in all of them.
    pub(in crate::eval) fn counts(&self, index: usize) -> bool {
        match *self {
            Self::Short { .. } => false,
            Self::Rows { columns, .. } => columns.get(index).is_some_and(|element| {
                !element.is_one_row && matches!(element.rows, RowsOfColumn::Counting(_))
            }),
        }
    }
}

/// The calculation for one element. It is called through a pointer, so that the
/// loops are compiled once and not for each function that uses them.
pub(in crate::eval) type Calculate<'f> = dyn FnMut(&Elements<'_, '_>) -> FormulaResult<Value> + 'f;

/// How often a calculation is done for rows that all show the same.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::eval) enum Repeats {
    /// Once for all of them.
    Once,
    /// For each one, because it draws a random number.
    EachRow,
}

/// Rows of all operands, cut where any of them is.
struct OperandRows<'c> {
    parts: Vec<Part<'c>>,
    count: usize,
    distinct_columns: usize,
}

impl<'c> OperandRows<'c> {
    fn from(operands: &[Source<'c>], size: Extent, row: usize) -> Self {
        let mut count = size.rows - row;
        let mut distinct_columns = 1;
        let mut parts = Vec::with_capacity(operands.len());
        for operand in operands {
            let (part, part_count) = operand.part_from(row, size.rows - row);
            count = count.min(part_count);
            distinct_columns = distinct_columns.max(part.distinct_columns(size.columns));
            parts.push(part);
        }

        Self {
            parts,
            count,
            distinct_columns,
        }
    }

    fn shows_one_row(&self) -> bool {
        self.parts.iter().all(|part| part.is_one_row)
    }

    fn column(&self, index: usize) -> Vec<Element<'c>> {
        self.parts.iter().map(|part| part.column(index)).collect()
    }

    /// The one row that all these rows show, or `None` when they differ, or a
    /// number that counts up may make them differ.
    fn repeated_row(&self, calculate: &mut Calculate<'_>) -> FormulaResult<Option<Vec<Value>>> {
        let is_one_row = self.count == 1;
        if !is_one_row && !self.parts.iter().all(|part| part.may_repeat()) {
            return Ok(None);
        }

        let has_read_count = Cell::new(false);
        let mut same = Vec::new();
        for index in 0..self.distinct_columns {
            same.push(calculate(&Elements::Rows {
                columns: &self.column(index),
                row: 0,
                has_read_count: &has_read_count,
            })?);
            if has_read_count.get() && !is_one_row {
                return Ok(None);
            }
        }

        Ok(Some(same))
    }

    /// The first `count` of these rows, column by column.
    fn written(
        &self,
        count: usize,
        of_numbers: Option<&dyn NumberRule>,
        calculate: &mut Calculate<'_>,
    ) -> FormulaResult<Vec<ColumnValues>> {
        let has_read_count = Cell::new(false);
        let mut block = Vec::new();
        for index in 0..self.distinct_columns {
            let columns = self.column(index);
            if let Some(values) = of_numbers.and_then(|short| short.column(&columns, count)) {
                block.push(values);
                continue;
            }

            let mut values = ColumnValues::with_capacity(count);
            for row in 0..count {
                values.push(calculate(&Elements::Rows {
                    columns: &columns,
                    row,
                    has_read_count: &has_read_count,
                })?);
            }
            block.push(values);
        }

        Ok(block)
    }
}

/// The array of `size` that `calculate` gives for each element of `operands`.
/// The empty rest of a column is calculated once.
pub(in crate::eval) fn calculate_elements(
    operands: &[Source<'_>],
    size: Extent,
    repeats: Repeats,
    calculate: &mut Calculate<'_>,
) -> FormulaResult<Cells<'static>> {
    calculate_pairs(operands, size, repeats, None, calculate)
}

/// [`calculate_elements`] with a shorter way for two columns of numbers.
/// `#NUM!` when the values that differ need more memory than an array may have:
/// `ROW(A:A)*COLUMN(1:1)` has 17 billion of them, `A:B&""` a few.
pub(in crate::eval) fn calculate_pairs(
    operands: &[Source<'_>],
    size: Extent,
    repeats: Repeats,
    of_numbers: Option<&dyn NumberRule>,
    calculate: &mut Calculate<'_>,
) -> FormulaResult<Cells<'static>> {
    if size.cells() <= SHORT_CELLS {
        let short: Option<Vec<ShortOperand<'_>>> = operands
            .iter()
            .map(|&operand| ShortOperand::of(operand))
            .collect();
        if let Some(operands) = &short {
            return short_cells(size, |row, column| {
                calculate(&Elements::Short {
                    operands,
                    row,
                    column,
                })
            });
        }
    }
    // Only a single row or a few are wider than a sheet.
    if size.columns > SPILL_MAX_COLS && size.cells() > SPILL_MAX_CELLS {
        return Err(FormulaError::Num);
    }

    // A short array gives its rows one at a time, which would cut the others.
    let in_blocks: Vec<Option<Cells<'_>>> = operands.iter().map(Source::in_blocks).collect();
    let sources: Vec<Source<'_>> = operands
        .iter()
        .zip(&in_blocks)
        .map(|(&operand, copy)| copy.as_ref().map_or(operand, Source::Cells))
        .collect();

    let mut result = CellsBuilder::new(size);
    let mut held_cells = 0;
    let mut row = 0;
    while row < size.rows {
        let rows = OperandRows::from(&sources, size, row);
        // A single row at the end of a longer array belongs to its last block.
        let may_be_same =
            size.rows == 1 || repeats == Repeats::Once && (rows.count > 1 || rows.shows_one_row());
        let same = if may_be_same {
            rows.repeated_row(calculate)?
        } else {
            None
        };

        row += if let Some(values) = same {
            result.push_tail(TailRow::Same(values), rows.count);
            rows.count
        } else {
            let count = rows.count.min(BLOCK_ROWS);
            held_cells += count * rows.distinct_columns;
            EvalMatrix::validate_held(held_cells)?;
            let written = rows.written(count, of_numbers, calculate)?;
            result.push_columns(written, count);
            count
        };
    }

    Ok(result.finish())
}
