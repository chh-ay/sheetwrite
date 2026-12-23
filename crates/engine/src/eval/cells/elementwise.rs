//! A calculation done for each element of several arrays: operators, `IF` and
//! its relatives, and functions that take one value but got a list.

use std::cell::Cell;

use crate::types::{FormulaError, FormulaResult, Value};

use super::super::not_loaded::unread_cell;
use super::super::shape::Extent;
use super::column::ColumnValues;
use super::{Cells, CellsBuilder, Few, Origin, Rows, Run, TailRow, BLOCK_ROWS};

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
                rows,
                column,
                is_one_row: self.is_one_row,
            },
            _ => Element {
                rows: Rows::Same(std::slice::from_ref(&OUTSIDE)),
                column: 0,
                is_one_row: true,
            },
        }
    }
}

/// One column of an operand, in rows that lie next to each other.
#[derive(Clone, Copy)]
struct Element<'c> {
    rows: Rows<'c>,
    column: usize,
    is_one_row: bool,
}

/// The operands' values at one place of the result.
pub(in crate::eval) struct Elements<'e, 'c> {
    columns: &'e [Element<'c>],
    row: usize,
    /// Whether a number was read that is another one in each row.
    has_read_count: &'e Cell<bool>,
}

impl Elements<'_, '_> {
    /// The value of operand `index`; empty for one that wasn't given.
    pub(in crate::eval) fn value(&self, index: usize) -> FormulaResult<Value> {
        let Some(&Element {
            rows,
            column,
            is_one_row,
        }) = self.columns.get(index)
        else {
            return Ok(Value::Blank);
        };
        if self.counts(index) {
            self.has_read_count.set(true);
        }

        rows.value(if is_one_row { 0 } else { self.row }, column)
            .ok_or_else(unread_cell)
    }

    /// Whether operand `index` is a number that counts up from row to row.
    /// What doesn't read it is the same in all of them.
    pub(in crate::eval) fn counts(&self, index: usize) -> bool {
        self.columns
            .get(index)
            .is_some_and(|element| !element.is_one_row && matches!(element.rows, Rows::Counting(_)))
    }
}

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

    fn column(&self, index: usize) -> Vec<Element<'c>> {
        self.parts.iter().map(|part| part.column(index)).collect()
    }

    /// The one row that all these rows show, or `None` when a number that
    /// counts up makes them differ.
    fn repeated_row(
        &self,
        calculate: &mut impl FnMut(&Elements<'_, '_>) -> FormulaResult<Value>,
    ) -> FormulaResult<Option<Few<Value>>> {
        if !self.parts.iter().all(|part| part.may_repeat()) {
            return Ok(None);
        }

        let has_read_count = Cell::new(false);
        let mut same = Few::new();
        for index in 0..self.distinct_columns {
            same.push(calculate(&Elements {
                columns: &self.column(index),
                row: 0,
                has_read_count: &has_read_count,
            })?);
            if has_read_count.get() {
                return Ok(None);
            }
        }

        Ok(Some(same))
    }

    /// The first `count` of these rows, column by column.
    fn written(
        &self,
        count: usize,
        calculate: &mut impl FnMut(&Elements<'_, '_>) -> FormulaResult<Value>,
    ) -> FormulaResult<Few<ColumnValues>> {
        let has_read_count = Cell::new(false);
        let mut block = Few::new();
        for index in 0..self.distinct_columns {
            let columns = self.column(index);
            let mut values = ColumnValues::with_capacity(count);
            for row in 0..count {
                values.push(calculate(&Elements {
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
    mut calculate: impl FnMut(&Elements<'_, '_>) -> FormulaResult<Value>,
) -> FormulaResult<Cells<'static>> {
    let mut result = CellsBuilder::new(size, Origin::Array);
    let mut row = 0;
    while row < size.rows {
        let rows = OperandRows::from(operands, size, row);
        let same = match repeats {
            Repeats::Once => rows.repeated_row(&mut calculate)?,
            Repeats::EachRow => None,
        };

        row += if let Some(values) = same {
            result.push_tail(TailRow::Same(values), rows.count);
            rows.count
        } else {
            let count = rows.count.min(BLOCK_ROWS);
            result.push_columns(rows.written(count, &mut calculate)?, count);
            count
        };
    }

    Ok(result.finish())
}
