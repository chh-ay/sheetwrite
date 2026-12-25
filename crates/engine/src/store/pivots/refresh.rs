//! Brings the cache of one pivot in step with its source.

use super::changed_rows::Pending;
use super::source::{SourceRect, StoreSource};
use super::{Pivot, SourceRef};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::pivot::{Changes, MustRebuild, PivotCache, PivotDefinition, SourceChange, UpdatedCache};
use crate::store::CellStore;
use crate::types::FormulaError;

impl CellStore {
    /// The caller clears the pending work. The pivot has no cache until this succeeds, so pending
    /// work is never cleared under a cache that did not take it.
    pub(super) fn refresh_pivot_cache(&self, pivot: &mut Pivot) -> Result<Changes, FormulaError> {
        let kept = pivot.cache.take();
        pivot.answers = None;
        for value in &pivot.saved.definition.values {
            let missing = value.measure.as_ref();
            if missing.is_some_and(|id| self.model_rows().measure(id).is_none()) {
                return Err(FormulaError::Ref);
            }
        }
        let mut source = match self.read_pivot_source(&pivot.saved.source) {
            Ok(source) => source,
            Err(error) => {
                pivot.source = None;
                // A failed model still reads its tables, so fixing a key or
                // a missing table must wake it.
                pivot.related = matches!(pivot.saved.source, SourceRef::Model { .. }).then(|| {
                    self.bindings
                        .tables
                        .iter()
                        .map(|(_, table)| SourceRect::table(table))
                        .collect()
                });
                return Err(error);
            }
        };
        let rect = source.rect;
        pivot.related = source
            .model
            .as_mut()
            .map(|model| std::mem::take(&mut model.dependencies));
        let reads_measures =
            (pivot.saved.definition.values.iter()).any(|value| value.measure.is_some());
        if let Some(related) = pivot.related.as_mut().filter(|_| reads_measures) {
            self.add_every_table(related);
        }

        // A calculated column's values follow every table, not the rows that
        // changed, so a pivot that groups by one builds anew.
        let reads_calculated = source
            .model
            .as_ref()
            .is_some_and(|model| model.reads_calculated);
        let must_build = pivot.pending.rebuild || reads_calculated || pivot.source != Some(rect);
        let base_rows = usize_from_u32(rect.rows);
        pivot.source = Some(rect);
        let (pending, definition) = (&mut pivot.pending, &pivot.saved.definition);
        let updated = kept
            .filter(|_| !must_build)
            .ok_or(MustRebuild)
            .and_then(|cache| update_cache(cache, pending, definition, &mut source, base_rows));
        let UpdatedCache { cache, changes } = if let Ok(current) = updated {
            current
        } else {
            if let Some(model) = source.model.as_mut() {
                model.list_items(definition);
            }
            UpdatedCache {
                cache: self.built_cache(definition, &source)?,
                changes: Changes::Layout,
            }
        };
        pivot.cache = Some(cache);
        Ok(changes)
    }

    /// A measure may read any table, so a pivot with a measure value recalculates on a change in
    /// any.
    fn add_every_table(&self, related: &mut Box<[SourceRect]>) {
        let mut rects = related.to_vec();
        for rect in self
            .bindings
            .tables
            .iter()
            .map(|(_, table)| SourceRect::table(table))
        {
            if !rects.contains(&rect) {
                rects.push(rect);
            }
        }
        *related = rects.into_boxed_slice();
    }
}

/// A model's item combinations are the cache's rows after the `base_rows` data rows. They stay
/// while no updated row moves to other items, and are listed again in place when one does; another
/// number of them builds anew.
fn update_cache(
    cache: PivotCache,
    pending: &mut Pending,
    definition: &PivotDefinition,
    source: &mut StoreSource<'_>,
    base_rows: usize,
) -> Result<UpdatedCache, MustRebuild> {
    let item_rows = (cache.source_rows())
        .checked_sub(base_rows)
        .ok_or(MustRebuild)?;

    let follows = match source.model.as_mut() {
        Some(model) => {
            model.keep_item_rows(item_rows);
            model.items_follow_rows()
        }
        None if item_rows == 0 => true,
        None => return Err(MustRebuild),
    };

    let &mut Pending {
        refilter: filters_changed,
        headers: headers_changed,
        ref mut rows,
        ..
    } = pending;
    let change = SourceChange {
        definition,
        filters_changed,
        headers_changed,
        rows,
    };

    let updated = cache.update(change, source)?;
    let regrouped = updated.changes.regrouped() || filters_changed || headers_changed;
    let Some(model) = source.model.as_mut().filter(|_| regrouped || !follows) else {
        return Ok(updated);
    };

    model.list_items(definition);
    if model.item_rows() != item_rows {
        return Err(MustRebuild);
    }

    // The pending rows are done: their buffer lists the combinations.
    rows.clear();
    rows.extend((base_rows..base_rows + item_rows).map(u32_from_usize));
    let change = SourceChange {
        definition,
        filters_changed: false,
        headers_changed: false,
        rows,
    };

    let listed = updated.cache.update(change, source)?;
    Ok(UpdatedCache {
        cache: listed.cache,
        changes: updated.changes.followed_by(listed.changes),
    })
}
