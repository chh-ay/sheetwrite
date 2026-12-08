//! Folding a measure's columns: parameters bound to table rows read straight
//! from the sheet, a literal number from its payload.

use crate::calc::Ast;
use crate::cells::payload_num;
use crate::convert::usize_from_u32;
use crate::store::CellStore;
use crate::types::{FormulaError, Value, KIND_NUMBER};

use super::super::super::functions::ReductionFold;
use super::super::super::settled_cell_value;
use super::{CallFrame, Slot};

/// Folds every value of `args` into `fold` when each argument is a
/// parameter bound to table rows (a measure's column in one pivot cell).
/// The values and their order are those [`super::read_slot_values`] reads. The
/// first error value stops the fold and is returned. `None`, having folded
/// nothing, when any argument is something else.
pub(in crate::eval) fn fold_row_parameters(
    store: &CellStore,
    frame: Option<&CallFrame>,
    arguments: &[Ast],
    fold: &mut ReductionFold,
) -> Option<Result<(), FormulaError>> {
    let active = frame?;
    let row_slot = |argument: &Ast| {
        let Ast::Parameter { depth, index, .. } = argument else {
            return None;
        };
        active
            .slot(*depth, *index)
            .filter(|slot| matches!(slot, Slot::Rows { .. }))
    };
    if arguments.is_empty()
        || !arguments
            .iter()
            .all(|argument| row_slot(argument).is_some())
    {
        return None;
    }
    Some(
        arguments
            .iter()
            .filter_map(row_slot)
            .try_for_each(|slot| fold_rows(store, slot, fold)),
    )
}

/// Folds the rows of one [`Slot::Rows`] column in order. A literal number
/// goes in from its payload, without building a value; every other cell is
/// read as [`super::row_value`] reads it.
fn fold_rows(store: &CellStore, slot: &Slot, fold: &mut ReductionFold) -> Result<(), FormulaError> {
    let Slot::Rows {
        sheet,
        col,
        first_row,
        rows,
    } = slot
    else {
        return Ok(());
    };
    if rows.is_empty() {
        return fold.push(&Value::Blank);
    }
    // Without its sheet every row reads `#REF!`, and the first one stops the read.
    let data = store
        .sheets
        .get(usize_from_u32(*sheet))
        .ok_or(FormulaError::Ref)?;
    let column = usize_from_u32(*col);
    for &data_row in rows.iter() {
        let row = usize_from_u32(*first_row) + usize_from_u32(data_row);
        let source = if data.cells.contains_cell(row, column) {
            data.cells.loaded_source_at(row, column)
        } else {
            None
        };
        if let Some((KIND_NUMBER, payload)) = source {
            let number = payload_num(payload);
            if number.is_finite() {
                fold.push_number(number);
                continue;
            }
        }
        let value = settled_cell_value(data, &store.strings, row, column, &store.formula_slots);
        if let Value::Error(error) = value {
            return Err(error);
        }
        fold.push(&value)?;
    }
    Ok(())
}
