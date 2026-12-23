//! The one loop of COUNTIF, SUMIFS, COUNTBLANK and the others: each criterion
//! marks the rows of a block, and the marked rows are counted or added up.

use std::cell::Cell;
use std::ops::Range;

use crate::cells::payload_num;
use crate::convert::f64_from_usize;
use crate::store::CellStore;
use crate::types::{EvalResult, FormulaError, Value, KIND_ERROR, KIND_NUMBER};

use super::super::cells::{ColumnRows, ColumnValues, Few};
use super::super::matrix::EvalMatrix;
use super::super::range_blocks::{BlockCopy, Blocks, RangeBlocks};
use super::super::EvalPass;
use super::{CriteriaRange, Criterion};

/// The most cells of a range that one step of the loop reads.
const BLOCK_CELLS: usize = 1_024;

type Marks = [u8; BLOCK_CELLS];

thread_local! {
    /// The marks of a scan, kept for the next one. A scan that starts inside
    /// another, for a formula that the other one reads, gets marks of its own.
    static MARKS: Cell<Option<Box<Marks>>> = const { Cell::new(None) };
}

/// What a criteria function computes from the cells whose criteria all match.
#[derive(Clone, Copy)]
pub(super) enum CriteriaFold {
    /// `COUNTIF` and `COUNTIFS`.
    Count,
    /// `SUMIF(S)`, or `AVERAGEIF(S)` when `average` is set.
    Sum { average: bool },
    /// `MAXIFS`, or `MINIFS` when `maximum` is unset.
    Extreme { maximum: bool },
}

/// A calculated array, column by column.
struct ArrayColumns {
    rows: usize,
    columns: Vec<ColumnValues>,
}

impl ArrayColumns {
    fn of(mut array: EvalMatrix) -> Self {
        let mut columns: Vec<_> = (0..array.columns)
            .map(|_| ColumnValues::with_capacity(array.rows))
            .collect();
        for (at, value) in std::mem::take(&mut array.values).into_iter().enumerate() {
            columns[at % array.columns].push(value);
        }
        Self {
            rows: array.rows,
            columns,
        }
    }
}

impl Blocks for ArrayColumns {
    fn stored_shape(&self) -> (usize, usize) {
        (self.rows, self.columns.len())
    }

    fn column<'s>(
        &'s self,
        column: usize,
        rows: Range<usize>,
        _: &'s mut Option<BlockCopy>,
        _: &mut EvalPass<'_>,
    ) -> Result<ColumnRows<'s>, FormulaError> {
        if rows.start >= self.rows {
            return Ok(ColumnRows::EMPTY);
        }

        let values = self.columns.get(column);
        Ok(values.map_or(ColumnRows::EMPTY, |found| {
            ColumnRows::Each(found.slice(rows.start, rows.len()))
        }))
    }
}

/// A range argument, ready to be read.
enum Source<'a> {
    Range(RangeBlocks<'a>),
    Array(ArrayColumns),
}

impl<'a> Source<'a> {
    fn open(
        range: CriteriaRange,
        store: &'a CellStore,
        depth: usize,
    ) -> Result<Self, FormulaError> {
        match range {
            CriteriaRange::Reference(area) => {
                RangeBlocks::open(store, area, depth).map(Self::Range)
            }
            CriteriaRange::Array(array) => Ok(Self::Array(ArrayColumns::of(array))),
        }
    }
}

impl Blocks for Source<'_> {
    fn stored_shape(&self) -> (usize, usize) {
        match self {
            Self::Range(range) => range.stored_shape(),
            Self::Array(array) => array.stored_shape(),
        }
    }

    #[inline]
    fn column<'s>(
        &'s self,
        column: usize,
        rows: Range<usize>,
        copy: &'s mut Option<BlockCopy>,
        pass: &mut EvalPass<'_>,
    ) -> Result<ColumnRows<'s>, FormulaError> {
        match self {
            Self::Range(range) => range.column(column, rows, copy, pass),
            Self::Array(array) => array.column(column, rows, copy, pass),
        }
    }
}

/// A criteria function and its arguments, each worked out once.
pub(super) struct CriteriaCall {
    pub(super) fold: CriteriaFold,
    /// The range to sum or take the extreme of, when it isn't the criteria range.
    pub(super) values: Option<CriteriaRange>,
    pub(super) criteria: Few<(CriteriaRange, Criterion)>,
}

/// `rows` rows of `columns` columns, from row `first` on.
#[derive(Clone, Copy)]
struct Tile {
    first: usize,
    rows: usize,
    first_column: usize,
    columns: usize,
}

struct Scan<'a> {
    fold: CriteriaFold,
    values: Option<Source<'a>>,
    criteria: Few<(Source<'a>, Criterion)>,
}

impl CriteriaCall {
    /// `#VALUE!` when the ranges aren't written with one size.
    pub(super) fn result(
        self,
        store: &CellStore,
        depth: usize,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalResult, FormulaError> {
        let ranges = self.criteria.as_slice().iter().map(|(range, _)| range);
        let mut sizes = ranges.chain(&self.values).map(CriteriaRange::size);
        let Some(size) = sizes.next() else {
            return Err(FormulaError::Value);
        };
        if sizes.any(|other| other != size) {
            return Err(FormulaError::Value);
        }

        let (rows, columns) = size;
        let criteria = self.criteria.try_map(|(range, criterion)| {
            Source::open(range, store, depth).map(|source| (source, criterion))
        })?;
        let values = match self.values {
            Some(range) => Some(Source::open(range, store, depth)?),
            None => None,
        };
        let scan = Scan {
            fold: self.fold,
            values,
            criteria,
        };
        scan.result(f64::from(rows) * f64::from(columns), pass)
    }
}

/// COUNTIF and COUNTBLANK: with one criterion, the cells are counted without
/// marks, and in any order.
pub(super) fn count_matching(
    store: &CellStore,
    range: CriteriaRange,
    criterion: &Criterion,
    depth: usize,
    pass: &mut EvalPass<'_>,
) -> Result<EvalResult, FormulaError> {
    let (rows, columns) = range.size();
    let written = f64::from(rows) * f64::from(columns);
    match range {
        CriteriaRange::Reference(area) => count_blocks(
            &RangeBlocks::open(store, area, depth)?,
            written,
            criterion,
            pass,
        ),
        CriteriaRange::Array(array) => {
            count_blocks(&ArrayColumns::of(array), written, criterion, pass)
        }
    }
}

/// `written` is how many cells the range has as the formula writes it.
#[inline]
fn count_blocks(
    source: &impl Blocks,
    written: f64,
    criterion: &Criterion,
    pass: &mut EvalPass<'_>,
) -> Result<EvalResult, FormulaError> {
    let (rows, columns) = source.stored_shape();
    let mut count = 0;
    for column in 0..columns {
        let mut first = 0;
        while first < rows {
            let end = rows.min(first + BLOCK_CELLS);
            let mut copy = None;
            let cells = source.column(column, first..end, &mut copy, pass)?;
            count += criterion.count(cells, end - first);
            first = end;
        }
    }

    let unread = written - f64_from_usize(rows) * f64_from_usize(columns);
    let unread_matches = if unread > 0.0 && criterion.matches_blank() {
        unread
    } else {
        0.0
    };
    Ok(Value::number(f64_from_usize(count) + unread_matches))
}

impl Scan<'_> {
    /// `written` is how many cells each range has as the formula writes it.
    fn result(&self, written: f64, pass: &mut EvalPass<'_>) -> Result<EvalResult, FormulaError> {
        let mut folded = Folded::new(self.fold);
        let mut marks = MARKS.take().unwrap_or_else(|| Box::new([0; BLOCK_CELLS]));
        let read = self.fold_strips(&mut folded, &mut marks, pass);
        MARKS.set(Some(marks));

        let unread = written - read?;
        Ok(folded.finish(self.fold, self.unread_matches(unread)))
    }

    /// How many of `unread` empty cells count.
    fn unread_matches(&self, unread: f64) -> f64 {
        let counts_empty = unread > 0.0
            && self
                .criteria
                .as_slice()
                .iter()
                .all(|(_, criterion)| criterion.matches_blank());
        if counts_empty {
            unread
        } else {
            0.0
        }
    }

    /// The end of the rows from `start` on that the same ranges store, and the
    /// columns of the widest of them.
    ///
    /// Ranges can reach past what their sheets store, each a different way. A
    /// long and a wide one have few cells between them, but span a huge
    /// rectangle, so the loop goes strip by strip over the stored cells.
    fn strip(&self, start: usize) -> Option<(usize, usize)> {
        let criteria = self.criteria.as_slice().iter().map(|(source, _)| source);
        let shapes = criteria
            .chain(&self.values)
            .map(Source::stored_shape)
            .filter(|&(rows, _)| rows > start);
        shapes.reduce(|(end, widest), (rows, columns)| (end.min(rows), widest.max(columns)))
    }

    /// Folds all stored cells and gives how many places it looked at.
    fn fold_strips(
        &self,
        folded: &mut Folded,
        marks: &mut Marks,
        pass: &mut EvalPass<'_>,
    ) -> Result<f64, FormulaError> {
        let mut read = 0.0;
        let mut start = 0;
        while let Some((end, columns)) = self.strip(start) {
            read += f64_from_usize(end - start) * f64_from_usize(columns);
            // Sums add row by row, so a block has whole rows if they fit.
            let block_rows = (BLOCK_CELLS / columns).max(1);
            while start < end {
                let rows = block_rows.min(end - start);
                for first_column in (0..columns).step_by(BLOCK_CELLS) {
                    let tile = Tile {
                        first: start,
                        rows,
                        first_column,
                        columns: BLOCK_CELLS.min(columns - first_column),
                    };
                    self.fold_tile(tile, folded, marks, pass)?;
                }
                start += rows;
            }
        }
        Ok(read)
    }

    fn fold_tile(
        &self,
        tile: Tile,
        folded: &mut Folded,
        marks: &mut Marks,
        pass: &mut EvalPass<'_>,
    ) -> Result<(), FormulaError> {
        let rows = tile.first..tile.first + tile.rows;
        let marks_here = &mut marks[..tile.rows * tile.columns];
        marks_here.fill(1);
        for (source, criterion) in self.criteria.as_slice() {
            for (at, column_marks) in marks_here.chunks_mut(tile.rows).enumerate() {
                let mut copy = None;
                let column = tile.first_column + at;
                let cells = source.column(column, rows.clone(), &mut copy, pass)?;
                criterion.mark(cells, column_marks);
            }
        }

        if matches!(self.fold, CriteriaFold::Count) {
            folded.count += marks_here
                .iter()
                .map(|&mark| usize::from(mark))
                .sum::<usize>();
            return Ok(());
        }

        let values = match (&self.values, self.criteria.as_slice()) {
            (Some(values), _) | (None, [(values, _), ..]) => values,
            (None, []) => return Err(FormulaError::Value),
        };
        if tile.columns == 1 {
            let mut copy = None;
            let cells = values.column(tile.first_column, rows, &mut copy, pass)?;
            return folded.add_column(cells, marks_here);
        }

        let mut copies: Vec<_> = (0..tile.columns).map(|_| None).collect();
        let columns = copies
            .iter_mut()
            .enumerate()
            .map(|(at, copy)| values.column(tile.first_column + at, rows.clone(), copy, pass))
            .collect::<Result<Vec<_>, _>>()?;
        for row in 0..tile.rows {
            for (at, &cells) in columns.iter().enumerate() {
                if marks_here[at * tile.rows + row] != 0 {
                    folded.add_cell(cells, row)?;
                }
            }
        }
        Ok(())
    }
}

/// The result so far.
struct Folded {
    fold: CriteriaFold,
    count: usize,
    sum: f64,
    /// Numbers added up.
    added: usize,
    extreme: Option<f64>,
}

impl Folded {
    const fn new(fold: CriteriaFold) -> Self {
        Self {
            fold,
            count: 0,
            sum: 0.0,
            added: 0,
            extreme: None,
        }
    }

    fn add_column(&mut self, cells: ColumnRows<'_>, marks: &[u8]) -> Result<(), FormulaError> {
        for (row, &mark) in marks.iter().enumerate() {
            if mark != 0 {
                self.add_cell(cells, row)?;
            }
        }
        Ok(())
    }

    /// An error in a matching row is the result. Texts, logical values and empty
    /// cells don't count.
    #[inline]
    fn add_cell(&mut self, cells: ColumnRows<'_>, row: usize) -> Result<(), FormulaError> {
        let ColumnRows::Each(values) = cells else {
            return Ok(());
        };
        let (kind, payload) = values.cell(row);
        match kind {
            KIND_NUMBER => {
                let number = payload_num(payload);
                if !number.is_finite() {
                    return Err(FormulaError::Num);
                }
                self.add_number(number);
                Ok(())
            }
            KIND_ERROR => Err(FormulaError::from_calculated_or_value_error(payload)),
            _ => Ok(()),
        }
    }

    #[inline]
    fn add_number(&mut self, number: f64) {
        match self.fold {
            CriteriaFold::Sum { .. } => {
                self.sum += number;
                self.added += 1;
            }
            CriteriaFold::Extreme { maximum } => {
                let better = |known: f64| {
                    if maximum {
                        known.max(number)
                    } else {
                        known.min(number)
                    }
                };
                self.extreme = Some(self.extreme.map_or(number, better));
            }
            CriteriaFold::Count => {}
        }
    }

    /// `unread` cells that no sheet stores count too.
    fn finish(self, fold: CriteriaFold, unread: f64) -> Value {
        match fold {
            CriteriaFold::Count => Value::number(f64_from_usize(self.count) + unread),
            CriteriaFold::Sum { average: true } if self.added == 0 => {
                Value::Error(FormulaError::DivZero)
            }
            CriteriaFold::Sum { average: true } => {
                Value::number(self.sum / f64_from_usize(self.added))
            }
            CriteriaFold::Sum { average: false } => Value::number(self.sum),
            CriteriaFold::Extreme { .. } => Value::number(self.extreme.unwrap_or_default()),
        }
    }
}

#[cfg(test)]
mod tests;
