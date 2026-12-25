//! [`PivotCache::update`] is the one way a pivot cache changes after its build. Edited source rows,
//! changed headers and new row filters become one list of rows to replace, and each row on it
//! leaves its groups with the values it had and enters again with the ones it has now.

use std::borrow::Cow;
use std::rc::Rc;

use super::axis::{NO_GROUP, ROOT};
use super::cache::{PivotCache, MAX_PIVOT_GROUPS};
use super::group_pair::GroupPair;
use super::grouping::GroupedSource;
use super::layout::report_filters;
use super::plan::{Aggregation, PivotDefinition};
use super::source::{item_label, PivotSource};
use super::totals::{contribution, Contribution, Partial, CONTRIBUTION_BLANK, CONTRIBUTION_TEXT};
use super::value_filters::Ranking;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::eval::analysis::grouping::key_part;
use crate::types::FormulaError;

/// An in-place row update keeps the new contributions of this many value fields on the stack. A
/// pivot with more updates its rows by leaving and entering their groups.
const IN_PLACE_VALUES: usize = 8;
/// What moving one row in or out of its groups costs, in rows a build groups: a move updates its
/// pair at every level, a build its leaf pair and rolls the levels up once. With three row fields
/// and one column field a move cost about 1.5 times a build's row.
const MOVE_COST: usize = 2;
/// A cache whose filters keep fewer than one source row in this many is built again rather than
/// given new filters: that pass tests every source row, and a build of the tenth a slicer click
/// keeps cost less than that pass.
const FEW_GROUPED_ROWS_DIVISOR: usize = 4;
/// New filters are first tried on this many blocks of neighbouring rows, spread over the source.
/// Spread, so sorted sources give a fair sample; neighbours, so items that repeat every few rows do
/// too.
const SAMPLE_BLOCKS: usize = 32;
const SAMPLE_BLOCK_ROWS: usize = 32;

/// Only a build from the source brings the pivot back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MustRebuild;

pub(crate) struct SourceChange<'a> {
    /// This differs from the definition the cache was built for in its row filters alone, and only
    /// with `filters_changed`.
    pub(crate) definition: &'a PivotDefinition,
    pub(crate) filters_changed: bool,
    pub(crate) headers_changed: bool,
    /// The rows can be in any order and repeated.
    pub(crate) rows: &'a mut Vec<u32>,
}

#[must_use = "the installed output is out of date until these changes are written"]
#[derive(Debug)]
pub(crate) enum Changes {
    /// Groups, their labels or the headers changed: the output needs a new layout.
    Layout,
    /// Only the aggregates of `pairs` changed; a pair may repeat.
    Cells {
        pairs: Vec<GroupPair>,
        moved_rows: bool,
    },
}

impl Changes {
    const fn none() -> Self {
        Self::Cells {
            pairs: Vec::new(),
            moved_rows: false,
        }
    }

    pub(crate) const fn regrouped(&self) -> bool {
        match self {
            Self::Layout => true,
            Self::Cells { moved_rows, .. } => *moved_rows,
        }
    }

    pub(crate) fn followed_by(self, later: Self) -> Self {
        match (self, later) {
            (
                Self::Cells {
                    mut pairs,
                    moved_rows,
                },
                Self::Cells {
                    pairs: later_pairs,
                    moved_rows: later_moved,
                },
            ) => {
                pairs.extend(later_pairs);
                Self::Cells {
                    pairs,
                    moved_rows: moved_rows || later_moved,
                }
            }
            (Self::Layout, _) | (_, Self::Layout) => Self::Layout,
        }
    }

    fn need_layout_if(&mut self, is_needed: bool) {
        if is_needed {
            *self = Self::Layout;
        }
    }

    const fn record_move(&mut self) {
        if let Self::Cells { moved_rows, .. } = self {
            *moved_rows = true;
        }
    }

    #[inline(always)]
    fn record_pair(&mut self, groups: GroupPair) {
        if let Self::Cells { pairs, .. } = self {
            pairs.push(groups);
        }
    }
}

pub(crate) struct UpdatedCache {
    pub(crate) cache: PivotCache,
    pub(crate) changes: Changes,
}

/// The rows are ascending and each is there once: a row that is both edited and moved by a filter
/// must leave its groups a single time.
struct StaleRows<'a>(Cow<'a, [u32]>);

impl<'a> StaleRows<'a> {
    fn new(rows: &'a mut Vec<u32>) -> Self {
        rows.sort_unstable();
        rows.dedup();
        Self(Cow::Borrowed(rows))
    }

    /// `is_stale` runs for every row below `count`, those already listed included.
    fn and(&self, count: usize, mut is_stale: impl FnMut(usize) -> bool) -> StaleRows<'static> {
        let mut listed = self.0.iter().peekable();
        let rows = (0..count)
            .filter(|&row| {
                let is_listed = listed
                    .next_if(|&&next| usize_from_u32(next) == row)
                    .is_some();
                is_stale(row) || is_listed
            })
            .map(u32_from_usize)
            .collect();

        StaleRows(Cow::Owned(rows))
    }
}

#[derive(Clone, Copy)]
pub(super) enum PairLevels {
    /// A build updates the leaf pair only and rolls the levels up later.
    Leaf,
    Every,
}

impl PivotCache {
    /// The result equals a cache built new from `source`, which has the rows the cache was built
    /// from. It is taken by value, so an update that fails or stops halfway leaves no cache to
    /// read.
    pub(crate) fn update(
        mut self,
        change: SourceChange<'_>,
        source: &impl PivotSource,
    ) -> Result<UpdatedCache, MustRebuild> {
        let SourceChange {
            definition,
            filters_changed,
            headers_changed,
            rows,
        } = change;

        if definition.rebuilds_on_edit(headers_changed) {
            return Err(MustRebuild);
        }

        let is_past_source = |field| field >= source.width();
        if filters_changed && definition.max_field().is_some_and(is_past_source) {
            return Err(MustRebuild);
        }

        let filters = filters_changed.then(|| definition.with_grouped_fields(self.source_width));
        let groups = Rc::clone(&self.groups);
        // Every update goes through the grouped source: one more instantiation of the row updates
        // for the plain source changed how the build loop inlined, and cost a build about 5%.
        let grouped = GroupedSource::new(source, &groups);

        let edited = StaleRows::new(rows);
        let changes = self.take_in(filters.as_ref(), headers_changed, &edited, &grouped)?;

        Ok(UpdatedCache {
            cache: self,
            changes,
        })
    }

    pub(crate) const fn source_rows(&self) -> usize {
        self.row_leaf.len()
    }

    fn take_in(
        &mut self,
        filters: Option<&PivotDefinition>,
        headers_changed: bool,
        edited: &StaleRows<'_>,
        source: &impl PivotSource,
    ) -> Result<Changes, MustRebuild> {
        let mut changes = Changes::none();
        if headers_changed {
            changes.need_layout_if(self.read_headers(source));
        }

        let ranked = self.rank_again(filters, edited, source)?;
        let mut stale = ranked.as_ref().unwrap_or(edited);

        let refiltered;
        if let Some(next) = filters {
            refiltered = self.refilter(next, stale, source)?;
            stale = &refiltered;
        }

        self.replace_rows(stale, source, &mut changes);
        Ok(changes)
    }

    /// When other items are hidden than before, returns `edited` with every row of an item that
    /// came in or went out.
    fn rank_again(
        &mut self,
        filters: Option<&PivotDefinition>,
        edited: &StaleRows<'_>,
        source: &impl PivotSource,
    ) -> Result<Option<StaleRows<'static>>, MustRebuild> {
        let Some(ranking) = self.ranking.as_deref_mut() else {
            return Ok(None);
        };
        let Ranking { twin, hidden } = ranking;
        let changes = twin.take_in(filters, false, edited, source)?;

        // Too many groups is the pivot's error, which only a build reports.
        if twin.group_count() > MAX_PIVOT_GROUPS {
            return Err(MustRebuild);
        }

        let now_hidden = twin.hidden_groups(&self.definition.value_filters);
        // With new groups an id may name another item than before, and new row filters bring
        // unedited rows into items already hidden.
        let same_rows =
            filters.is_none() && matches!(changes, Changes::Cells { .. }) && now_hidden == *hidden;
        *hidden = now_hidden;

        let value_filtered = &mut self.value_filtered;
        let mut flips = |row: usize| {
            let is_left_out = twin.left_out(row, hidden);
            std::mem::replace(&mut value_filtered[row], is_left_out) != is_left_out
        };

        if same_rows {
            for &row in edited.0.iter() {
                flips(usize_from_u32(row));
            }

            return Ok(None);
        }

        Ok(Some(edited.and(twin.row_leaf.len(), flips)))
    }

    /// Returns `stale` with every row that `next` decides differently about. Fails when a build
    /// costs less than moving those rows, or when other fields filter the report.
    fn refilter(
        &mut self,
        next: &PivotDefinition,
        stale: &StaleRows<'_>,
        source: &impl PivotSource,
    ) -> Result<StaleRows<'static>, MustRebuild> {
        let grouped_rows = usize_from_u32(self.row_axis.groups[usize_from_u32(ROOT)].rows);
        if grouped_rows * FEW_GROUPED_ROWS_DIVISOR < self.row_leaf.len() {
            return Err(MustRebuild);
        }

        // A report filter's row shows the name of its field, which only a new layout writes.
        let pages = report_filters(next);
        let field_of = |definition: &PivotDefinition, page: usize| definition.filters[page].field;
        let is_renamed = |&page: &usize| field_of(next, page) != field_of(&self.definition, page);
        if pages != self.pages || pages.iter().any(is_renamed) {
            return Err(MustRebuild);
        }

        self.definition.filters.clone_from(&next.filters);
        self.definition.date_filters.clone_from(&next.date_filters);
        self.definition
            .label_filters
            .clone_from(&next.label_filters);
        self.has_row_filters = self.definition.has_row_filters();

        if self.is_build_cheaper(source) {
            return Err(MustRebuild);
        }

        let has_pages = !self.pages.is_empty();
        Ok(stale.and(self.row_leaf.len(), |row| {
            if has_pages {
                self.track_pages(row, source);
            }
            self.passes_filters(row, source) != self.holds(row)
        }))
    }

    /// This judges from a sample, because a pass over every row would be lost work before a build.
    fn is_build_cheaper(&mut self, source: &impl PivotSource) -> bool {
        let count = self.row_leaf.len();
        let spacing = count.div_ceil(SAMPLE_BLOCKS).max(SAMPLE_BLOCK_ROWS);
        let (mut kept, mut moved) = (0, 0);

        for start in (0..count).step_by(spacing) {
            for row in start..count.min(start + SAMPLE_BLOCK_ROWS) {
                let passes = self.passes_filters(row, source);
                kept += usize::from(passes);
                moved += usize::from(passes != self.holds(row));
            }
        }

        moved * MOVE_COST > kept
    }

    /// This says whether `row` passed the filters when it was last read. A key error keeps a row
    /// that passed out of its groups.
    fn holds(&self, row: usize) -> bool {
        self.row_leaf[row] != NO_GROUP
            || (!self.key_errors.is_empty() && self.key_errors.contains_key(&u32_from_usize(row)))
    }

    /// The cache keeps what each row contributed, so a row leaves its groups with its old values,
    /// whatever `source` holds now.
    fn replace_rows(
        &mut self,
        rows: &StaleRows<'_>,
        source: &impl PivotSource,
        changes: &mut Changes,
    ) {
        let mut row_orphans = Vec::new();
        let mut col_orphans = Vec::new();
        for &row in rows.0.iter() {
            let index = usize_from_u32(row);
            self.track_pages(index, source);
            let keys_read = match self.update_values(index, source, changes) {
                RowUpdate::InPlace => continue,
                RowUpdate::KeysRead => true,
                RowUpdate::Skipped => false,
            };
            let row_leaf = self.row_leaf[index];
            let col_leaf = self.col_leaf[index];
            self.remove_row(index, changes);
            if self.enter_row(index, source, keys_read, changes) {
                self.apply_row(index, true, PairLevels::Every, changes);
            }
            if self.row_leaf[index] != row_leaf || self.col_leaf[index] != col_leaf {
                changes.record_move();
            }

            // The old axis membership stays until the replacement enters: changing a singleton's
            // value must not destroy its layout.
            if row_leaf == NO_GROUP {
                continue;
            }

            let kept_row = self.row_leaf[index];
            let kept_col = self.col_leaf[index];
            changes.need_layout_if(
                self.row_axis
                    .leave(row_leaf, row, kept_row, &mut row_orphans),
            );
            changes.need_layout_if(
                self.col_axis
                    .leave(col_leaf, row, kept_col, &mut col_orphans),
            );
        }

        // Later rows of the batch still had their old groups while earlier rows left, so new label
        // rows are found only now.
        let relabeled_row =
            self.row_axis
                .adopt_donors(&row_orphans, &self.row_leaf, &self.definition.rows, source);
        let relabeled_column = self.col_axis.adopt_donors(
            &col_orphans,
            &self.col_leaf,
            &self.definition.columns,
            source,
        );
        changes.need_layout_if(relabeled_row || relabeled_column);
    }

    /// Returns whether a header changed. The names of calculated fields follow the source's headers
    /// and stay.
    fn read_headers(&mut self, source: &impl PivotSource) -> bool {
        let mut changed = false;
        for (field, header) in self.headers.iter_mut().enumerate().take(source.width()) {
            let current = source.header(field);
            if *header != current {
                *header = current;
                changed = true;
            }
        }
        changed
    }

    /// The contributions are recorded but not added to any pair. Returns whether the row passed the
    /// filters and its keys hold no error. With `keys_ready`, the caller has checked both and left
    /// the keys in `self.keys`.
    pub(super) fn enter_row(
        &mut self,
        row: usize,
        source: &impl PivotSource,
        keys_ready: bool,
        changes: &mut Changes,
    ) -> bool {
        if !keys_ready {
            if !self.passes_filters(row, source) {
                return false;
            }
            // Every key is checked first, so a key error leaves both axes as they were.
            if let Err(error) = self.read_keys(row, source) {
                self.key_errors.insert(row as u32, error);
                return false;
            }
        }
        let keys = std::mem::take(&mut self.keys);
        let (row_keys, col_keys) = keys.split_at(self.definition.rows.len());
        let (row_leaf, row_changed) = self.row_axis.enter(row_keys, row as u32);
        let (col_leaf, col_changed) = self.col_axis.enter(col_keys, row as u32);
        self.keys = keys;
        changes.need_layout_if(row_changed || col_changed);
        self.row_leaf[row] = row_leaf;
        self.col_leaf[row] = col_leaf;

        let values = self.definition.values.len();
        for (index, value) in self.definition.values.iter().enumerate() {
            let entered = contribution(
                value.aggregation,
                source.value(row, value.field),
                &mut self.folded,
                &mut self.texts,
            );
            self.contribution_kinds[row * values + index] = entered.kind;
            self.contribution_payloads[row * values + index] = entered.payload;
        }
        true
    }

    /// This stops at the first key that holds an error.
    fn read_keys(&mut self, row: usize, source: &impl PivotSource) -> Result<(), FormulaError> {
        let mut keys = std::mem::take(&mut self.keys);
        keys.clear();
        let mut result = Ok(());
        for &field in self.definition.rows.iter().chain(&self.definition.columns) {
            let value = source.value(row, field);
            if let Err(error) = key_part(&value) {
                result = Err(error);
                break;
            }
            keys.push(value);
        }
        self.keys = keys;
        result
    }

    /// Filters of a grouped field compare the item text the output shows. `#[inline(always)]` keeps
    /// this in the build loop, which runs it per source row, although the refilter pass calls it
    /// too.
    #[inline(always)]
    fn passes_filters(&mut self, row: usize, source: &impl PivotSource) -> bool {
        if self.value_filtered.get(row).copied().unwrap_or(false) {
            return false;
        }
        if !self.has_row_filters {
            return true;
        }
        let (groups, width) = (&self.groups, self.source_width);
        let item = |field: usize| item_label(groups, width, field, source.value(row, field));
        self.definition
            .filters
            .iter()
            .all(|filter| filter.keeps(&item(filter.field), &mut self.folded))
            && (self.definition.date_filters.is_empty() || self.passes_dates(row, source))
            && self
                .definition
                .label_filters
                .iter()
                .all(|filter| filter.keeps(&item(filter.field)))
    }

    /// This is kept out of [`Self::passes_filters`] so a pivot without date filters pays one check.
    #[inline(never)]
    fn passes_dates(&self, row: usize, source: &impl PivotSource) -> bool {
        self.definition
            .date_filters
            .iter()
            .all(|filter| filter.keeps(&source.value(row, filter.field)))
    }

    /// Each pair on the row's paths takes the old values out and the new ones in with one lookup,
    /// where leaving and entering the groups looks every pair up twice. A row that its keys or
    /// filter fields move changes nothing; see [`RowUpdate`].
    fn update_values(
        &mut self,
        row: usize,
        source: &impl PivotSource,
        changes: &mut Changes,
    ) -> RowUpdate {
        let (row_leaf, col_leaf) = (self.row_leaf[row], self.col_leaf[row]);
        let values = self.definition.values.len();
        if values > IN_PLACE_VALUES || row_leaf == NO_GROUP || !self.passes_filters(row, source) {
            return RowUpdate::Skipped;
        }
        if self.read_keys(row, source).is_err() {
            // The caller's `enter_row` reads the keys again and records the error.
            return RowUpdate::Skipped;
        }
        let (row_keys, col_keys) = self.keys.split_at(self.definition.rows.len());
        let kept = self.row_axis.selects(row_leaf, row_keys, row as u32)
            && self.col_axis.selects(col_leaf, col_keys, row as u32);
        if !kept {
            return RowUpdate::KeysRead;
        }

        let mut contributions = [Contribution::BLANK; IN_PLACE_VALUES];
        for (slot, value) in contributions.iter_mut().zip(&self.definition.values) {
            *slot = contribution(
                value.aggregation,
                source.value(row, value.field),
                &mut self.folded,
                &mut self.texts,
            );
        }
        self.replace_contributions(row, &contributions[..values], changes);
        RowUpdate::InPlace
    }

    fn replace_contributions(
        &mut self,
        row: usize,
        contributions: &[Contribution],
        changes: &mut Changes,
    ) {
        let mut row_path = std::mem::take(&mut self.row_path);
        let mut col_path = std::mem::take(&mut self.col_path);
        self.row_axis.path(self.row_leaf[row], &mut row_path);
        self.col_axis.path(self.col_leaf[row], &mut col_path);
        let values = self.definition.values.len();
        for &row_group in &row_path {
            for &column_group in &col_path {
                let groups = GroupPair {
                    row: row_group,
                    column: column_group,
                };
                self.replace_pair_contributions(row, groups, contributions);
                changes.record_pair(groups);
            }
        }
        self.row_path = row_path;
        self.col_path = col_path;

        for (index, value) in self.definition.values.iter().enumerate() {
            let offset = row * values + index;
            if value.aggregation == Aggregation::DistinctCount
                && self.contribution_kinds[offset] == CONTRIBUTION_TEXT
            {
                self.texts
                    .release(self.contribution_payloads[offset] as u32);
            }
            self.contribution_kinds[offset] = contributions[index].kind;
            self.contribution_payloads[offset] = contributions[index].payload;
        }
    }

    /// This is inlined into its one caller, so the path loop compiles as one body.
    #[inline(always)]
    fn replace_pair_contributions(
        &mut self,
        row: usize,
        groups: GroupPair,
        contributions: &[Contribution],
    ) {
        let values = self.definition.values.len();
        let slot = self.pair_slot(groups, false) as usize;
        for (index, value) in self.definition.values.iter().enumerate() {
            let offset = row * values + index;
            let old = Contribution {
                kind: self.contribution_kinds[offset],
                payload: self.contribution_payloads[offset],
            };
            let partial = &mut self.partials[slot * values + index];
            partial.update(value.aggregation, old, row as u32, false);
            partial.update(value.aggregation, contributions[index], row as u32, true);
            #[cfg(test)]
            {
                self.aggregate_updates += 2;
            }
        }
    }

    fn remove_row(&mut self, row: usize, changes: &mut Changes) {
        if self.key_errors.remove(&(row as u32)).is_some() {
            return;
        }
        if self.row_leaf[row] == NO_GROUP {
            return;
        }
        self.apply_row(row, false, PairLevels::Every, changes);

        let values = self.definition.values.len();
        for (index, value) in self.definition.values.iter().enumerate() {
            let offset = row * values + index;
            if value.aggregation == Aggregation::DistinctCount
                && self.contribution_kinds[offset] == CONTRIBUTION_TEXT
            {
                self.texts
                    .release(self.contribution_payloads[offset] as u32);
            }
            self.contribution_kinds[offset] = CONTRIBUTION_BLANK;
            self.contribution_payloads[offset] = 0;
        }

        self.row_leaf[row] = NO_GROUP;
        self.col_leaf[row] = NO_GROUP;
    }

    /// The build shares this loop, so the always-inlined pair lookup and aggregate update are not
    /// expanded into one more loop body.
    pub(super) fn apply_row(
        &mut self,
        row: usize,
        adding: bool,
        levels: PairLevels,
        changes: &mut Changes,
    ) {
        let mut row_path = std::mem::take(&mut self.row_path);
        let mut col_path = std::mem::take(&mut self.col_path);
        if matches!(levels, PairLevels::Every) {
            self.row_axis.path(self.row_leaf[row], &mut row_path);
            self.col_axis.path(self.col_leaf[row], &mut col_path);
        } else {
            row_path.clear();
            row_path.push(self.row_leaf[row]);
            col_path.clear();
            col_path.push(self.col_leaf[row]);
        }

        for &row_group in &row_path {
            for &column_group in &col_path {
                let groups = GroupPair {
                    row: row_group,
                    column: column_group,
                };
                self.apply_pair(row, groups, adding);
                changes.record_pair(groups);
            }
        }

        self.row_path = row_path;
        self.col_path = col_path;
    }

    /// This is inlined into its one caller, so the path loop compiles as one body.
    #[inline(always)]
    fn apply_pair(&mut self, row: usize, groups: GroupPair, adding: bool) {
        let values = self.definition.values.len();
        let slot = self.pair_slot(groups, adding);
        for (index, value) in self.definition.values.iter().enumerate() {
            let contribution = Contribution {
                kind: self.contribution_kinds[row * values + index],
                payload: self.contribution_payloads[row * values + index],
            };
            self.partials[slot as usize * values + index].update(
                value.aggregation,
                contribution,
                row as u32,
                adding,
            );
            #[cfg(test)]
            {
                self.aggregate_updates += 1;
            }
        }
        if !adding {
            self.release_pair(groups, slot);
        }
    }

    // This is inline at both callers, as `Partial::update` is.
    #[inline(always)]
    fn pair_slot(&mut self, groups: GroupPair, adding: bool) -> u32 {
        if let Some(&slot) = self.pairs.get(&groups.key()) {
            if adding {
                self.pair_rows[slot as usize] += 1;
            }
            return slot;
        }
        debug_assert!(adding, "a removed row's pairs exist");
        self.new_pair(groups, 1)
    }

    /// The slot has empty aggregates and counts `rows` rows.
    pub(super) fn new_pair(&mut self, groups: GroupPair, rows: u32) -> u32 {
        let slot = if let Some(slot) = self.free_pairs.pop() {
            self.pair_rows[slot as usize] = rows;
            slot
        } else {
            self.pair_rows.push(rows);
            let values = self.definition.values.len();
            self.partials
                .resize_with(self.partials.len() + values, Partial::default);
            (self.pair_rows.len() - 1) as u32
        };
        self.pairs.insert(groups.key(), slot);
        slot
    }

    fn release_pair(&mut self, groups: GroupPair, slot: u32) {
        let rows = &mut self.pair_rows[slot as usize];
        *rows -= 1;
        if *rows == 0 {
            self.pairs.remove(&groups.key());
            let values = self.definition.values.len();
            for partial in &mut self.partials[slot as usize * values..(slot as usize + 1) * values]
            {
                *partial = Partial::default();
            }
            self.free_pairs.push(slot);
        }
    }
}

/// What [`PivotCache::update_values`] did with a row.
enum RowUpdate {
    /// The row kept its groups, and its new values replaced the old ones.
    InPlace,
    /// A key moved the row. Its keys, free of errors, are in `keys`, and the filters passed.
    KeysRead,
    /// The caller reads the row again: it was not grouped, a filter now drops it, a key holds an
    /// error, or the pivot has more than [`IN_PLACE_VALUES`] value fields.
    Skipped,
}
