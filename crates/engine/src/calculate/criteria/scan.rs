//! The one loop of COUNTIF, SUMIFS, COUNTBLANK and the others: each criterion
//! marks the rows of a block, and the marked rows are counted or added up.

use std::cell::Cell;
use std::ops::Range;

use crate::convert::f64_from_usize;
use crate::sheet::cells::payload_num;
use crate::sheet::cells::RawCells;
use crate::store::CellStore;
use crate::value::types::CellRange;
use crate::value::types::EvalResult;
use crate::value::types::FormulaError;
use crate::value::types::Value;
use crate::value::types::KIND_ERROR;
use crate::value::types::KIND_NUMBER;

use super::super::cells::{ColumnRows, ColumnValues, Few};
use super::super::matrix::EvalMatrix;
use super::super::range_blocks::{
    reads_storage, BlockCopy, Blocks, RangeBlocks, SingleCells, TypedCells,
};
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
    fn of(array: &EvalMatrix) -> Self {
        let column_at = |index: usize| {
            let mut values = ColumnValues::with_capacity(array.rows);
            for run in array.cells().runs() {
                let rows = run.rows.column(index);
                (0..run.count).for_each(|row| values.push(rows.value(row)));
            }
            values
        };
        Self {
            rows: array.rows,
            columns: (0..array.columns).map(column_at).collect(),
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
    ) -> Option<ColumnRows<'s>> {
        if rows.start >= self.rows {
            return Some(ColumnRows::EMPTY);
        }

        let values = self.columns.get(column);
        Some(values.map_or(ColumnRows::EMPTY, |found| {
            ColumnRows::Each(found.slice(rows.start, rows.len()))
        }))
    }
}

impl SingleCells for ArrayColumns {
    fn cell(&self, row: usize, column: usize, _: &mut EvalPass<'_>) -> Result<Value, FormulaError> {
        Ok(match self.columns.get(column) {
            Some(values) if row < self.rows => values.slice(row, 1).value(0),
            _ => Value::Blank,
        })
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
            CriteriaRange::Array(array) => Ok(Self::Array(ArrayColumns::of(&array))),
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
    ) -> Option<ColumnRows<'s>> {
        match self {
            Self::Range(range) => range.column(column, rows, copy, pass),
            Self::Array(array) => array.column(column, rows, copy, pass),
        }
    }
}

impl SingleCells for Source<'_> {
    fn cell(
        &self,
        row: usize,
        column: usize,
        pass: &mut EvalPass<'_>,
    ) -> Result<Value, FormulaError> {
        match self {
            Self::Range(range) => range.cell(row, column, pass),
            Self::Array(array) => array.cell(row, column, pass),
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

impl Tile {
    /// The first block of `rows` of `columns` columns. A block has whole rows if
    /// they fit, because sums add row by row.
    fn first_of(rows: &Range<usize>, columns: usize) -> Self {
        let most_rows = if columns == 1 {
            BLOCK_CELLS
        } else {
            BLOCK_CELLS.div_euclid(columns).max(1)
        };
        Self {
            first: rows.start,
            rows: most_rows.min(rows.len()),
            first_column: 0,
            columns: BLOCK_CELLS.min(columns),
        }
    }

    /// The block after this one: more columns of the same row, or more rows.
    fn next_of(self, rows: &Range<usize>, columns: usize) -> Option<Self> {
        let column = self.first_column + self.columns;
        if column < columns {
            return Some(Self {
                first_column: column,
                columns: BLOCK_CELLS.min(columns - column),
                ..self
            });
        }

        let first = self.first + self.rows;
        (first < rows.end).then(|| Self {
            first,
            rows: self.rows.min(rows.end - first),
            first_column: 0,
            columns: BLOCK_CELLS.min(columns),
        })
    }

    /// The row and column of each cell, row by row.
    fn cells(self) -> impl Iterator<Item = (usize, usize)> {
        (self.first..self.first + self.rows).flat_map(move |row| {
            (self.first_column..self.first_column + self.columns).map(move |column| (row, column))
        })
    }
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
    match range {
        CriteriaRange::Reference(area) => count_area(store, area, criterion, depth, pass),
        CriteriaRange::Array(array) => {
            let count = count_all(&Source::Array(ArrayColumns::of(&array)), criterion, pass)?;
            Ok(Value::number(f64_from_usize(count)))
        }
    }
}

/// [`count_matching`] in a range.
pub(super) fn count_area(
    store: &CellStore,
    area: CellRange,
    criterion: &Criterion,
    depth: usize,
    pass: &mut EvalPass<'_>,
) -> Result<EvalResult, FormulaError> {
    let stored = TypedCells::open(store, area)?;
    let typed = if reads_storage(depth) {
        count_finished(&stored, criterion, pass)
    } else {
        None
    };
    let count = if let Some(count) = typed {
        count
    } else {
        let range = RangeBlocks::around(stored, store, area, depth);
        count_all(&Source::Range(range), criterion, pass)?
    };

    let (rows, columns) = stored.stored_shape();
    let unread = written_cells(area) - f64_from_usize(rows) * f64_from_usize(columns);
    let unread_matches = if unread > 0.0 && criterion.matches_blank() {
        unread
    } else {
        0.0
    };
    Ok(Value::number(f64_from_usize(count) + unread_matches))
}

fn written_cells(area: CellRange) -> f64 {
    let rows = area.row_end - area.row_start + 1;
    let columns = area.col_end - area.col_start + 1;
    f64::from(rows) * f64::from(columns)
}

#[inline(never)]
fn count_all(
    source: &Source<'_>,
    criterion: &Criterion,
    pass: &mut EvalPass<'_>,
) -> Result<usize, FormulaError> {
    count_finished(source, criterion, pass)
        .map_or_else(|| count_cell_by_cell(source, criterion, pass), Ok)
}

/// `None` when a block has to be read cell by cell.
#[inline]
fn count_finished(
    source: &impl Blocks,
    criterion: &Criterion,
    pass: &mut EvalPass<'_>,
) -> Option<usize> {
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
    Some(count)
}

#[cold]
#[inline(never)]
fn count_cell_by_cell(
    source: &Source<'_>,
    criterion: &Criterion,
    pass: &mut EvalPass<'_>,
) -> Result<usize, FormulaError> {
    let (rows, columns) = source.stored_shape();
    let mut count = 0;
    for row in 0..rows {
        for column in 0..columns {
            count += usize::from(criterion.matches(&source.cell(row, column, pass)?));
        }
    }
    Ok(count)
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
            let rows = start..end;
            let mut next = Some(Tile::first_of(&rows, columns));
            while let Some(tile) = next {
                self.fold_tile(tile, folded, marks, pass)?;
                next = tile.next_of(&rows, columns);
            }
            start = end;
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
        if self.fold_finished(tile, folded, marks, pass)? {
            Ok(())
        } else {
            self.fold_cell_by_cell(tile, folded, pass)
        }
    }

    fn values(&self) -> Option<&Source<'_>> {
        let criteria = self.criteria.as_slice();
        self.values
            .as_ref()
            .or_else(|| criteria.first().map(|(source, _)| source))
    }

    #[cold]
    #[inline(never)]
    fn fold_cell_by_cell(
        &self,
        tile: Tile,
        folded: &mut Folded,
        pass: &mut EvalPass<'_>,
    ) -> Result<(), FormulaError> {
        let values = match self.fold {
            CriteriaFold::Count => None,
            CriteriaFold::Sum { .. } | CriteriaFold::Extreme { .. } => self.values(),
        };

        for (row, column) in tile.cells() {
            // Every criteria range is read, also where one before it doesn't
            // match. What Excel does there isn't recorded.
            let mut is_match = true;
            for (source, criterion) in self.criteria.as_slice() {
                is_match &= criterion.matches(&source.cell(row, column, pass)?);
            }

            // Excel reads the summed cell only in rows that match. The formula of
            // another row may read this one, which is no loop then.
            if is_match {
                let value =
                    values.map_or(Ok(Value::Blank), |source| source.cell(row, column, pass))?;
                folded.add_value(&value)?;
            }
        }
        Ok(())
    }

    /// Clears the marks, column by column, where a criterion doesn't match.
    fn mark(&self, tile: Tile, marks: &mut [u8], pass: &mut EvalPass<'_>) -> Option<()> {
        let rows = tile.first..tile.first + tile.rows;
        for (source, criterion) in self.criteria.as_slice() {
            for (at, column_marks) in marks.chunks_mut(tile.rows).enumerate() {
                let mut copy = None;
                let column = tile.first_column + at;
                let cells = source.column(column, rows.clone(), &mut copy, pass)?;
                criterion.mark(cells, column_marks);
            }
        }
        Some(())
    }

    /// `false`, before anything is folded, when a cell isn't loaded or not
    /// calculated yet.
    fn fold_finished(
        &self,
        tile: Tile,
        folded: &mut Folded,
        marks: &mut Marks,
        pass: &mut EvalPass<'_>,
    ) -> Result<bool, FormulaError> {
        let rows = tile.first..tile.first + tile.rows;
        let marks_here = &mut marks[..tile.rows * tile.columns];
        marks_here.fill(1);
        if self.mark(tile, marks_here, pass).is_none() {
            return Ok(false);
        }

        if !marks_here.contains(&1) {
            return Ok(true);
        }

        if matches!(self.fold, CriteriaFold::Count) {
            folded.count += marks_here
                .iter()
                .map(|&mark| usize::from(mark))
                .sum::<usize>();
            return Ok(true);
        }

        let Some(values) = self.values() else {
            return Err(FormulaError::Value);
        };
        if tile.columns == 1 {
            let mut copy = None;
            let Some(cells) = values.column(tile.first_column, rows, &mut copy, pass) else {
                return Ok(false);
            };
            folded.add_column(cells, marks_here)?;
            return Ok(true);
        }

        let mut copies: Vec<_> = (0..tile.columns).map(|_| None).collect();
        let read: Option<Vec<_>> = copies
            .iter_mut()
            .enumerate()
            .map(|(at, copy)| values.column(tile.first_column + at, rows.clone(), copy, pass))
            .collect();
        let Some(columns) = read else {
            return Ok(false);
        };

        for (row, column) in tile.cells() {
            let (row_here, column_here) = (row - tile.first, column - tile.first_column);
            if marks_here[column_here * tile.rows + row_here] != 0 {
                folded.add_cell(columns[column_here], row_here)?;
            }
        }
        Ok(true)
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
        let ColumnRows::Each(values) = cells else {
            return Ok(());
        };
        if !matches!(self.fold, CriteriaFold::Sum { .. }) {
            let mut marked = marks.iter().enumerate().filter(|&(_, &mark)| mark != 0);
            return marked.try_for_each(|(row, _)| self.add_cell(cells, row));
        }

        // Most of a long SUMIFS is spent here.
        let RawCells { kinds, payloads } = values.raw();
        let (mut sum, mut added) = (self.sum, self.added);
        for ((&mark, &kind), &payload) in marks.iter().zip(kinds).zip(payloads) {
            if mark == 0 {
                continue;
            }

            let number = f64::from_bits(payload);
            match kind {
                KIND_NUMBER if number.is_finite() => {
                    sum += number;
                    added += 1;
                }
                KIND_NUMBER => return Err(FormulaError::Num),
                KIND_ERROR => return Err(FormulaError::from_calculated_or_value_error(payload)),
                _ => {}
            }
        }
        (self.sum, self.added) = (sum, added);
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

    /// [`Self::add_cell`] for a value.
    fn add_value(&mut self, value: &Value) -> Result<(), FormulaError> {
        match value {
            Value::Number(number) if number.is_finite() => self.add_number(*number),
            Value::Number(_) => return Err(FormulaError::Num),
            Value::Error(error) => return Err(*error),
            Value::Text(_) | Value::Bool(_) | Value::Blank => {}
        }
        // A count takes every match, whatever its value.
        self.count += usize::from(matches!(self.fold, CriteriaFold::Count));
        Ok(())
    }

    #[inline]
    fn add_number(&mut self, number: f64) {
        match self.fold {
            CriteriaFold::Sum { .. } => {
                self.sum += number;
                self.added += 1;
            }
            CriteriaFold::Extreme { maximum } => {
                let better = if maximum { f64::max } else { f64::min };
                let known = self.extreme.unwrap_or(number);
                self.extreme = Some(better(known, number));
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
