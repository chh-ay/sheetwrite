use rustc_hash::FxHashSet;

use super::bind::Function;
use super::eval::count_value;
use super::filter::{RowSet, ScanRows, ValueKey};
use super::model::ColumnCells;
use super::scalar::order;
use crate::convert::f64_from_usize;
use crate::value::types::FormulaError;
use crate::value::types::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum FoldKind {
    Sum,
    Average,
    /// `COUNT`, `COUNTA` and `COUNTX` count values that are not BLANK in Excel's data model.
    NonBlank,
    Blank,
    Distinct,
    Min,
    Max,
}

impl FoldKind {
    pub(super) const fn of(function: Function) -> Option<Self> {
        Some(match function {
            Function::Sum | Function::SumX => Self::Sum,
            Function::Average | Function::AverageX => Self::Average,
            Function::Count | Function::CountA | Function::CountX => Self::NonBlank,
            Function::CountBlank => Self::Blank,
            Function::DistinctCount => Self::Distinct,
            Function::Min | Function::MinX => Self::Min,
            Function::Max | Function::MaxX => Self::Max,
            Function::CountRows
            | Function::Calculate
            | Function::Table(_)
            | Function::Related
            | Function::Divide
            | Function::If
            | Function::IfError
            | Function::IsBlank
            | Function::IsError
            | Function::Blank
            | Function::True
            | Function::False
            | Function::And
            | Function::Or
            | Function::Not
            | Function::MinPair
            | Function::MaxPair
            | Function::UseRelationship => return None,
        })
    }
}

pub(super) struct Fold {
    kind: FoldKind,
    total: f64,
    count: usize,
    extreme: Option<Value>,
    distinct: FxHashSet<ValueKey>,
}

impl Fold {
    pub(super) fn new(kind: FoldKind) -> Self {
        Self {
            kind,
            total: 0.0,
            count: 0,
            extreme: None,
            distinct: FxHashSet::default(),
        }
    }

    /// Sums and averages read numbers only, as in DAX; an error stops the fold.
    pub(super) fn add(&mut self, value: Value) -> Result<(), FormulaError> {
        if let Value::Error(error) = value {
            return Err(error);
        }
        match self.kind {
            FoldKind::Sum | FoldKind::Average => {
                if let Value::Number(number) = value {
                    self.total += number;
                    self.count += 1;
                }
            }
            FoldKind::NonBlank => self.count += usize::from(value != Value::Blank),
            FoldKind::Blank => self.count += usize::from(value == Value::Blank),
            FoldKind::Distinct => {
                if let Some(key) = ValueKey::of(&value) {
                    self.distinct.insert(key);
                }
            }
            FoldKind::Min => self.extreme(std::cmp::Ordering::Less, value)?,
            FoldKind::Max => self.extreme(std::cmp::Ordering::Greater, value)?,
        }
        Ok(())
    }

    /// A model column holds one type. In a worksheet column of mixed types numbers win over text,
    /// and booleans are skipped, as the worksheet functions skip them in ranges.
    fn extreme(&mut self, wanted: std::cmp::Ordering, value: Value) -> Result<(), FormulaError> {
        let replace = match (&self.extreme, &value) {
            (_, Value::Blank | Value::Bool(_)) | (Some(Value::Number(_)), Value::Text(_)) => false,
            (None, _) | (Some(Value::Text(_)), Value::Number(_)) => true,
            (Some(current), _) => order(&value, current)? == wanted,
        };
        if replace {
            self.extreme = Some(value);
        }
        Ok(())
    }

    /// A sum or average of no numbers is BLANK, as in DAX.
    pub(super) fn finish(self) -> Value {
        match self.kind {
            FoldKind::Sum | FoldKind::Average if self.count == 0 => Value::Blank,
            FoldKind::Sum => Value::Number(self.total),
            FoldKind::Average => Value::Number(self.total / f64_from_usize(self.count)),
            FoldKind::NonBlank | FoldKind::Blank => count_value(self.count),
            FoldKind::Distinct => count_value(self.distinct.len()),
            FoldKind::Min | FoldKind::Max => self.extreme.unwrap_or(Value::Blank),
        }
    }
}

pub(super) fn fold_rows(cells: &ColumnCells<'_>, rows: &RowSet, kind: FoldKind) -> Value {
    let mut fold = Fold::new(kind);
    let scanned = match rows.scan_rows() {
        ScanRows::Below(count) => fold_column(cells, 0..count, &mut fold),
        ScanRows::Listed(listed) => fold_column(cells, listed.iter().copied(), &mut fold),
    };
    let blank = if rows.has_blank_row() {
        fold.add(Value::Blank)
    } else {
        Ok(())
    };
    match scanned.and(blank) {
        Ok(()) => fold.finish(),
        Err(error) => Value::Error(error),
    }
}

/// A sum reads a literal number from its payload, without building a value; the first error stops
/// the fold.
fn fold_column(
    cells: &ColumnCells<'_>,
    rows: impl Iterator<Item = u32>,
    fold: &mut Fold,
) -> Result<(), FormulaError> {
    let sums = matches!(fold.kind, FoldKind::Sum | FoldKind::Average);
    for row in rows {
        if let Some(number) = cells.literal_number(row).filter(|_| sums) {
            fold.total += number;
            fold.count += 1;
            continue;
        }
        fold.add(cells.value(row))?;
    }
    Ok(())
}

/// Folds the values `read` gives for a calculated or a stored column. This is out of line, so the
/// fold of worksheet columns, the hot one, does not grow.
#[inline(never)]
pub(super) fn fold_read_rows(read: impl Fn(u32) -> Value, rows: &RowSet, kind: FoldKind) -> Value {
    let mut fold = Fold::new(kind);
    let mut add_row = |row: u32| fold.add(read(row));
    let scanned = match rows.scan_rows() {
        ScanRows::Below(count) => (0..count).try_for_each(&mut add_row),
        ScanRows::Listed(listed) => listed.iter().copied().try_for_each(&mut add_row),
    };
    let blank = if rows.has_blank_row() {
        fold.add(Value::Blank)
    } else {
        Ok(())
    };
    match scanned.and(blank) {
        Ok(()) => fold.finish(),
        Err(error) => Value::Error(error),
    }
}
