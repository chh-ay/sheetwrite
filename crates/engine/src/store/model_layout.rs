//! The layout of a model pivot whose values are measures, with the items
//! Excel's pivot table over its data model lists (#1446): an item stays when
//! some measure is not BLANK in one of its cells, and its parents stay with
//! it; every other item is left out. The source lists the candidate items
//! (see `model_items`), the measures decide.

use super::measures::MeasureValue;
use super::pivots::SourceRef;
use super::CellStore;
use crate::convert::usize_from_u32;
use crate::pivot::{PivotCache, PivotLayout};
use crate::types::{FormulaError, Value};

/// A pivot's layout and the measure values at their offsets in it.
pub(super) struct LaidOutPivot {
    pub(super) layout: PivotLayout,
    /// One per measure cell of `layout`; empty for a pivot off the model.
    pub(super) measures: Vec<MeasureValue>,
}

impl CellStore {
    /// The layout of `cache` and, for a model source, its measure values.
    /// A model pivot whose every value is a measure leaves out the items
    /// whose every measure is BLANK.
    pub(super) fn pivot_layout(
        &self,
        cache: &PivotCache,
        source: &SourceRef,
    ) -> Result<LaidOutPivot, FormulaError> {
        let SourceRef::Model { table, fields } = source else {
            return cache.layout().map(|layout| LaidOutPivot {
                layout,
                measures: Vec::new(),
            });
        };
        let layout = cache.layout()?;
        let mut measures = self.pivot_measure_cells(cache, &layout, table, fields);
        let measures_only = !cache.values().is_empty()
            && cache.values().iter().all(|value| value.measure.is_some());
        let left_out = measures_only
            .then(|| blank_items(cache, &measures))
            .flatten();
        let Some(LeftOut { rows, columns }) = left_out else {
            return Ok(LaidOutPivot { layout, measures });
        };
        // The kept cells move to their offsets in the layout without the
        // items left out; the others go.
        let kept = cache.layout_leaving_out(&rows, &columns)?;
        measures.retain_mut(|cell| {
            kept.value_offset(cell.groups.0, cell.groups.1, cell.slot)
                .is_some_and(|offset| {
                    cell.offset = offset;
                    true
                })
        });
        Ok(LaidOutPivot {
            layout: kept,
            measures,
        })
    }
}

/// Groups a layout leaves out, flagged by group id on each axis.
struct LeftOut {
    rows: Vec<bool>,
    columns: Vec<bool>,
}

/// The row and column groups to leave out: every group with no value that
/// is not BLANK, unless a group under it has one. `None` when every group
/// keeps a value.
fn blank_items(cache: &PivotCache, values: &[MeasureValue]) -> Option<LeftOut> {
    // Every group shows at least one cell, so without a BLANK cell every
    // group keeps a value.
    if values.iter().all(|cell| cell.value != Value::Blank) {
        return None;
    }
    let mut kept_rows = vec![false; cache.axis_groups(true)];
    let mut kept_columns = vec![false; cache.axis_groups(false)];
    for cell in values.iter().filter(|cell| cell.value != Value::Blank) {
        keep_with_parents(cache, true, cell.groups.0, &mut kept_rows);
        keep_with_parents(cache, false, cell.groups.1, &mut kept_columns);
    }
    let rows = groups_left_out(cache, true, &kept_rows);
    let columns = groups_left_out(cache, false, &kept_columns);
    (rows.contains(&true) || columns.contains(&true)).then_some(LeftOut { rows, columns })
}

/// Flags `group` and its parents as kept in `kept`. The depth bounds the
/// walk: a parent is one level up.
fn keep_with_parents(cache: &PivotCache, on_rows: bool, group: u32, kept: &mut [bool]) {
    let mut current = group;
    for _ in 0..=cache.group_depth(on_rows, group) {
        match kept.get_mut(usize_from_u32(current)) {
            Some(flag) if !*flag => *flag = true,
            Some(_) | None => return,
        }
        current = cache.group_parent(on_rows, current);
    }
}

/// The groups of one axis not in `kept`, except the grand total; none on
/// an axis without fields, where the grand total is the only group.
fn groups_left_out(cache: &PivotCache, on_rows: bool, kept: &[bool]) -> Vec<bool> {
    if cache.axis_width(on_rows) == 0 {
        return Vec::new();
    }
    kept.iter()
        .enumerate()
        .map(|(group, &is_kept)| group != 0 && !is_kept)
        .collect()
}
