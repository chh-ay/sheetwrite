//! How far past a sheet's data a function reads its ranges.

use super::analysis;
use super::clipped_range::ClippedRange;
use super::matrix::argument_range;
use super::shape::Extent;
use crate::calc::{Ast, Func};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellRange, FormulaResult};

/// What a function does with the cells at the same place in two ranges.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pairing {
    /// It reads each range on its own.
    None,
    /// It leaves out a pair with an empty cell, but compares the sizes.
    Filled,
    /// A pair of empty cells changes its result.
    All,
}

impl Pairing {
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other function reads its ranges one by one; listing the 200 other Func variants adds nothing"
    )]
    fn of(func: Func) -> Self {
        match func {
            Func::SumProduct | Func::Correl | Func::CovarianceS | Func::CovarianceP => Self::Filled,
            Func::Analysis(id) => analysis::pairing(id),
            _ => Self::None,
        }
    }
}

/// The size in which a call reads its ranges, with empty cells where the sheet
/// stores none.
#[derive(Clone, Copy, Debug)]
pub(super) enum ReadSize {
    /// What the sheet stores.
    Stored,
    /// What the formula writes.
    Written,
    /// All ranges are written in one size, and none has data past this one.
    Common(Extent),
}

impl ReadSize {
    pub(super) fn of_call(
        store: &CellStore,
        func: Func,
        arguments: &[Ast],
        sheet: SheetHandle,
    ) -> Self {
        // It writes a delimiter for each empty cell, unless it leaves them out.
        let keeps_empty = func == Func::TextJoin
            && !matches!(
                arguments.get(1),
                None | Some(Ast::Bool(true) | Ast::Missing)
            );
        if keeps_empty {
            return Self::Written;
        }

        match Pairing::of(func) {
            Pairing::None => Self::Stored,
            Pairing::Filled => {
                common_size(store, arguments, sheet).map_or(Self::Written, Self::Common)
            }
            Pairing::All => Self::Written,
        }
    }

    /// The size in which `range` is read; `stored` is the part that its sheet
    /// stores.
    pub(super) fn of_range(
        self,
        store: &CellStore,
        range: CellRange,
        stored: Extent,
    ) -> FormulaResult<Extent> {
        match self {
            Self::Stored => Ok(stored),
            Self::Written => store.array_size(range),
            Self::Common(size) => Ok(size),
        }
    }
}

/// The size that holds the data of every range in `arguments`. `None` when
/// their written sizes differ, or when an argument may be a list that isn't
/// written as a range.
fn common_size(store: &CellStore, arguments: &[Ast], sheet: SheetHandle) -> Option<Extent> {
    let names = store.name_scope(sheet);
    let mut written = None;
    let mut common = Extent::CELL;
    for argument in arguments {
        let Some(range) = argument_range(argument, names) else {
            if matches!(argument, Ast::Num(_) | Ast::Cell(..) | Ast::AbsCell(..)) {
                continue;
            }
            return None;
        };

        let size = store.array_size(range).ok()?;
        if *written.get_or_insert(size) != size {
            return None;
        }

        let ClippedRange { rows, columns, .. } = ClippedRange::of(store, range).ok()?;
        common = Extent {
            rows: common.rows.max(rows),
            columns: common.columns.max(columns),
        };
    }

    Some(common)
}
