//! The one way a pivot cache changes after its build: [`PivotCache::update`]
//! takes edited source rows, changed headers and new row filters together.
//! They become one list of rows to replace, and each row on it leaves its
//! groups with the values it had and enters again with the ones it has now.

use super::*;
use crate::convert::{u32_from_usize, usize_from_u32};

/// The cache is gone; only a build from the source brings the pivot back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MustRebuild;

/// What changed since a pivot's cache was built or last updated.
pub(crate) struct SourceChange<'a> {
    /// Differs from the definition the cache was built for in its row
    /// filters alone, and only with `filters_changed`.
    pub(crate) definition: &'a PivotDefinition,
    pub(crate) filters_changed: bool,
    pub(crate) headers_changed: bool,
    /// Edited source rows, in any order and possibly repeated.
    pub(crate) rows: &'a mut Vec<u32>,
}

/// What an update changed in the output.
#[must_use = "the installed output is out of date until these changes are written"]
#[derive(Debug)]
pub(crate) enum Changes {
    /// Groups, their labels or the headers: the output needs a new layout.
    Layout,
    /// Only the aggregates of `pairs`, which may repeat.
    Cells {
        pairs: Vec<(u32, u32)>,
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

    /// Whether any row is in other groups than before.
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
    fn record_pair(&mut self, row_group: u32, col_group: u32) {
        if let Self::Cells { pairs, .. } = self {
            pairs.push((row_group, col_group));
        }
    }
}

pub(crate) struct UpdatedCache {
    pub(crate) cache: PivotCache,
    pub(crate) changes: Changes,
}

/// Source rows to replace, ascending and each once: a row that is both
/// edited and moved by a filter must leave its groups a single time.
struct StaleRows<'a>(Cow<'a, [u32]>);

impl<'a> StaleRows<'a> {
    fn new(rows: &'a mut Vec<u32>) -> Self {
        rows.sort_unstable();
        rows.dedup();
        Self(Cow::Borrowed(rows))
    }

    /// Adds the rows below `count` that `is_stale` names. It runs for every
    /// row, those already listed included.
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

/// The pairs of a source row's groups that [`PivotCache::apply_row`] updates.
#[derive(Clone, Copy)]
pub(super) enum PairLevels {
    /// The leaf pair only, which a build rolls up later.
    Leaf,
    Every,
}

impl PivotCache {
    /// The cache after `change`, equal to one built new from `source`, which
    /// has the rows the cache was built from. By value, so an update that
    /// fails or stops halfway leaves no cache to read.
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
        // Through the grouped source only: one more instantiation of the row
        // updates for the plain source changed how the build loop inlined,
        // and cost a build about 5%.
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

    /// `filters` is the resolved definition with the new row filters.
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

    /// Ranks the items of the value filters again and marks the rows of those
    /// now hidden. When other items are hidden than before, returns `edited`
    /// with every row of an item that came in or went out.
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
        // With new groups an id may name another item than before, and new
        // row filters bring unedited rows into items already hidden.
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

    /// Takes the row filters of `next` and returns `stale` with every row they
    /// decide differently about. Fails when a build costs less than moving
    /// those rows, or when other fields filter the report.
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

        // A report filter's row shows the name of its field, which only a new
        // layout writes.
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

    /// Whether a build costs less than moving the rows that the new filters
    /// decide differently about. Judged from a sample, because a pass over
    /// every row would be lost work before a build.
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

    /// Whether `row` passed the filters when it was last read. A key error
    /// keeps a row that passed out of its groups.
    fn holds(&self, row: usize) -> bool {
        self.row_leaf[row] != NO_GROUP
            || (!self.key_errors.is_empty() && self.key_errors.contains_key(&u32_from_usize(row)))
    }

    /// The cache keeps what each row contributed, so a row leaves its groups
    /// with its old values, whatever `source` holds now.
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

            // Keep the old axis membership until the replacement enters:
            // changing a singleton's value must not destroy its layout.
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

        // Later rows of the batch still had their old groups while earlier
        // rows left, so find new label rows only now.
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

    /// Returns whether a header changed. The names of calculated fields follow
    /// the source's headers and stay.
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

    /// Groups `row` on both axes and records its contributions, without
    /// adding them to any pair. Returns whether the row passed the filters
    /// and its keys hold no error. With `keys_ready`, the caller has checked
    /// both and left the keys in `self.keys`.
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
            // Read and check every key first, so a key error leaves both
            // axes as they were.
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
            let (kind, payload) = contribution(
                value.aggregation,
                source.value(row, value.field),
                &mut self.folded,
                &mut self.texts,
            );
            self.contribution_kinds[row * values + index] = kind;
            self.contribution_payloads[row * values + index] = payload;
        }
        true
    }

    /// Reads `row`'s row and column keys into `self.keys`, stopping at the
    /// first key that holds an error.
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

    /// Whether `row` passes every filter. Filters of a grouped field
    /// compare the item text the output shows. `#[inline(always)]` keeps it
    /// in the build loop, which runs it per source row, although the
    /// refilter pass calls it too.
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

    /// Whether `row` passes every date filter; kept out of
    /// [`Self::passes_filters`] so a pivot without them pays one check.
    #[inline(never)]
    fn passes_dates(&self, row: usize, source: &impl PivotSource) -> bool {
        self.definition
            .date_filters
            .iter()
            .all(|filter| filter.keeps(&source.value(row, filter.field)))
    }

    /// Replaces the values `row` contributes when its keys and filter fields
    /// keep it in its groups: each pair on its paths takes the old values
    /// out and the new ones in with one lookup, where leaving and entering
    /// the groups looks every pair up twice. Any other row changes nothing;
    /// see [`RowUpdate`] for what it leaves behind.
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

        let mut contributions = [(CONTRIBUTION_BLANK, 0); IN_PLACE_VALUES];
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

    /// Swaps `row`'s recorded contributions for `contributions` in every
    /// pair on its paths, then records them.
    fn replace_contributions(
        &mut self,
        row: usize,
        contributions: &[(u8, u64)],
        changes: &mut Changes,
    ) {
        let mut row_path = std::mem::take(&mut self.row_path);
        let mut col_path = std::mem::take(&mut self.col_path);
        self.row_axis.path(self.row_leaf[row], &mut row_path);
        self.col_axis.path(self.col_leaf[row], &mut col_path);
        let values = self.definition.values.len();
        for &row_group in &row_path {
            for &col_group in &col_path {
                self.replace_pair_contributions(row, (row_group, col_group), contributions);
                changes.record_pair(row_group, col_group);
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
            (
                self.contribution_kinds[offset],
                self.contribution_payloads[offset],
            ) = contributions[index];
        }
    }

    /// [`Self::replace_contributions`] in the pair of `groups`. Inline into
    /// its one caller, so the path loop compiles as one body.
    #[inline(always)]
    fn replace_pair_contributions(
        &mut self,
        row: usize,
        (row_group, col_group): (u32, u32),
        contributions: &[(u8, u64)],
    ) {
        let values = self.definition.values.len();
        let slot = self.pair_slot(row_group, col_group, false) as usize;
        for (index, value) in self.definition.values.iter().enumerate() {
            let offset = row * values + index;
            let old = (
                self.contribution_kinds[offset],
                self.contribution_payloads[offset],
            );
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

    /// Adds or removes `row`'s contribution in the pairs of its row and
    /// column groups that `levels` names. The build shares this loop instead
    /// of a loop of its own, so the always-inlined pair lookup and aggregate
    /// update are not expanded into one more loop body.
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
            for &col_group in &col_path {
                self.apply_pair(row, (row_group, col_group), adding);
                changes.record_pair(row_group, col_group);
            }
        }

        self.row_path = row_path;
        self.col_path = col_path;
    }

    /// [`Self::apply_row`] in the pair of `groups`. Inline into its one
    /// caller, so the path loop compiles as one body.
    #[inline(always)]
    fn apply_pair(&mut self, row: usize, (row_group, col_group): (u32, u32), adding: bool) {
        let values = self.definition.values.len();
        let slot = self.pair_slot(row_group, col_group, adding);
        for (index, value) in self.definition.values.iter().enumerate() {
            let contribution = (
                self.contribution_kinds[row * values + index],
                self.contribution_payloads[row * values + index],
            );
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
            self.release_pair(row_group, col_group, slot);
        }
    }

    // Inline at both callers, as `Partial::update` is.
    #[inline(always)]
    fn pair_slot(&mut self, row_group: u32, col_group: u32, adding: bool) -> u32 {
        if let Some(&slot) = self.pairs.get(&pair_key(row_group, col_group)) {
            if adding {
                self.pair_rows[slot as usize] += 1;
            }
            return slot;
        }
        debug_assert!(adding, "a removed row's pairs exist");
        self.new_pair(row_group, col_group, 1)
    }

    /// Gives the pair of `row_group` and `col_group` a slot of empty
    /// aggregates, counting `rows` rows.
    pub(super) fn new_pair(&mut self, row_group: u32, col_group: u32, rows: u32) -> u32 {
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
        self.pairs.insert(pair_key(row_group, col_group), slot);
        slot
    }

    fn release_pair(&mut self, row_group: u32, col_group: u32, slot: u32) {
        let rows = &mut self.pair_rows[slot as usize];
        *rows -= 1;
        if *rows == 0 {
            self.pairs.remove(&pair_key(row_group, col_group));
            let values = self.definition.values.len();
            for partial in &mut self.partials[slot as usize * values..(slot as usize + 1) * values]
            {
                *partial = Partial::default();
            }
            self.free_pairs.push(slot);
        }
    }
}
