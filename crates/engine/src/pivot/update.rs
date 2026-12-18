//! Incremental updates of a pivot cache: source rows that changed enter and
//! leave their groups, filters re-run over the rows whose items they hide or
//! show, and the row-by-column pair slots follow.

use super::*;

/// The pairs of a source row's groups that [`PivotCache::apply_row`] updates.
#[derive(Clone, Copy)]
pub(super) enum PairLevels {
    /// The leaf pair only, which a build rolls up later.
    Leaf,
    /// The pairs at every level of both axes.
    Every,
}

impl PivotCache {
    /// Replaces the contribution of each row in `rows` (ascending, no
    /// repeats, inside the source the cache was built from) with its current
    /// values. With value filters, the twin updates the same rows and ranks
    /// the items again; only when the items a filter hides change does every
    /// source row whose item came in or went out update too. Returns whether
    /// a row moved to other groups, or the groups changed.
    pub(crate) fn update_rows(&mut self, rows: &[u32], source: &impl PivotSource) -> bool {
        let groups = Rc::clone(&self.groups);
        self.update_grouped_rows(rows, &GroupedSource::new(source, &groups))
    }

    /// The number of source rows the cache was built from and updates.
    pub(crate) const fn source_rows(&self) -> usize {
        self.row_leaf.len()
    }

    /// Whether this cache groups so few source rows that building it again
    /// costs less than [`Self::refilter`]'s pass over every source row, as
    /// after a click that keeps one slicer item.
    pub(crate) fn groups_few_rows(&self) -> bool {
        let grouped_rows = self.row_axis.groups[ROOT as usize].rows as usize;
        grouped_rows * FEW_GROUPED_ROWS_DIVISOR < self.row_leaf.len()
    }

    /// Takes the row filters of `next` (keep-lists, date ranges and label
    /// filters, grouped fields numbered as saved) in one pass over the
    /// source rows. When few rows change, only they leave or enter their
    /// groups: ticking one more item of a multi-select slicer moves that
    /// item's rows. When a move would cost more than grouping the rows left,
    /// the cache is built again from that pass without testing the filters
    /// a second time. The rest of `next` must equal the cache's definition,
    /// and neither has value filters. Returns `false` when that build fails;
    /// the caller then builds the cache from scratch, which reports the error.
    pub(crate) fn refilter(&mut self, next: &PivotDefinition, source: &impl PivotSource) -> bool {
        if next
            .max_field()
            .is_some_and(|field| field >= source.width())
        {
            return false;
        }
        let resolved = next.with_grouped_fields(self.source_width);
        self.definition.filters.clone_from(&resolved.filters);
        self.definition
            .date_filters
            .clone_from(&resolved.date_filters);
        self.definition
            .label_filters
            .clone_from(&resolved.label_filters);
        self.has_row_filters = self.definition.has_row_filters();
        // Report filters keep a bit per source row and filter. When the
        // filters that are report filters change, the caller builds anew.
        if report_filters(&self.definition) != self.pages {
            return false;
        }
        let groups = Rc::clone(&self.groups);
        // Through the grouped source only, as edits read it: one more
        // instantiation of the row updates for the plain source changed how
        // the build loop inlined, and cost a build about 5%.
        self.refilter_rows(
            &resolved,
            &GroupedSource::new(source, &groups),
            Rc::clone(&groups),
        )
    }

    /// [`Self::refilter`] of a `resolved` definition, read from `source`
    /// with the cache's `groups`.
    fn refilter_rows(
        &mut self,
        resolved: &PivotDefinition,
        source: &impl PivotSource,
        groups: Rc<[FieldGroup]>,
    ) -> bool {
        // A row passed the old filters when it entered its groups or holds
        // a key error.
        let has_key_errors = !self.key_errors.is_empty();
        let passed = |cache: &Self, row: usize| {
            cache.row_leaf[row] != NO_GROUP
                || (has_key_errors && cache.key_errors.contains_key(&(row as u32)))
        };
        let mut left_out = vec![false; self.row_leaf.len()];
        let (mut kept, mut moved) = (0, 0);
        let has_pages = !self.pages.is_empty();
        for (row, is_left_out) in left_out.iter_mut().enumerate() {
            // A report filter's new items change which rows it leaves out.
            if has_pages {
                self.track_pages(row, source);
            }
            let passes = self.passes_filters(row, source);
            *is_left_out = !passes;
            kept += usize::from(passes);
            moved += usize::from(passed(self, row) != passes);
        }
        if moved * MOVE_COST <= kept {
            // Listed only now: a rebuild needs no list of the moved rows.
            let moved_rows: Vec<u32> = (0..left_out.len())
                .filter(|&row| passed(self, row) == left_out[row])
                .map(|row| row as u32)
                .collect();
            self.update_grouped_rows(&moved_rows, source);
            return true;
        }
        // Same value fields, so the measure names the store gave them stay.
        let outputs = std::mem::take(&mut self.outputs);
        // Free the old rows before the build allocates new ones, as a build
        // from scratch does; a failed build leaves the caller to rebuild.
        self.row_leaf = Vec::new();
        self.col_leaf = Vec::new();
        self.contribution_kinds = Vec::new();
        self.contribution_payloads = Vec::new();
        self.pairs = FxHashMap::default();
        self.pair_rows = Vec::new();
        let Ok(mut rebuilt) = Self::build_leaving_out(resolved, source, groups, left_out) else {
            return false;
        };
        // The pass decided the rows; later edits test the filters again.
        rebuilt.value_filtered = Vec::new();
        rebuilt.outputs = outputs;
        *self = rebuilt;
        true
    }

    /// [`Self::update_rows`] from a source with the grouped fields.
    fn update_grouped_rows(&mut self, rows: &[u32], source: &impl PivotSource) -> bool {
        let Some(mut ranking) = self.ranking.take() else {
            return self.update_source_rows(rows, source);
        };
        ranking.twin.update_grouped_rows(rows, source);
        // A group created or removed may reuse an id, so ids then compare
        // nothing: every row checks its state.
        let regrouped = std::mem::replace(&mut ranking.twin.relayout, false);
        let hidden = ranking.twin.hidden_groups(&self.definition.value_filters);
        let changed: Vec<u32> = if !regrouped && hidden == ranking.hidden {
            rows.to_vec()
        } else {
            (0..self.value_filtered.len() as u32)
                .filter(|&row| {
                    rows.binary_search(&row).is_ok()
                        || ranking.twin.left_out(row as usize, &hidden)
                            != self.value_filtered[row as usize]
                })
                .collect()
        };
        ranking.hidden = hidden;
        for &row in &changed {
            self.value_filtered[row as usize] =
                ranking.twin.left_out(row as usize, &ranking.hidden);
        }
        self.ranking = Some(ranking);
        self.update_source_rows(&changed, source)
    }

    /// [`Self::update_rows`] of a cache without value filters, or of the
    /// rows whose filter state a value-filtered cache has set.
    fn update_source_rows(&mut self, rows: &[u32], source: &impl PivotSource) -> bool {
        let mut row_orphans = Vec::new();
        let mut col_orphans = Vec::new();
        let mut moved = false;
        for &row in rows {
            let index = row as usize;
            self.track_pages(index, source);
            let keys_read = match self.update_values(index, source) {
                RowUpdate::InPlace => continue,
                RowUpdate::KeysRead => true,
                RowUpdate::Skipped => false,
            };
            let row_leaf = self.row_leaf[index];
            let col_leaf = self.col_leaf[index];
            self.remove_row(index);
            if keys_read {
                self.enter_checked_row(index, source);
            } else {
                self.add_row(index, source);
            }
            moved |= self.row_leaf[index] != row_leaf || self.col_leaf[index] != col_leaf;

            // Keep the old axis membership until the replacement enters:
            // changing a singleton's value must not destroy its layout.
            if row_leaf == NO_GROUP {
                continue;
            }

            let kept_row = self.row_leaf[index];
            let kept_col = self.col_leaf[index];
            self.relayout |= self
                .row_axis
                .leave(row_leaf, row, kept_row, &mut row_orphans);
            self.relayout |= self
                .col_axis
                .leave(col_leaf, row, kept_col, &mut col_orphans);
        }

        // Later rows of the batch still had their old groups while earlier
        // rows left, so find new label rows only now.
        self.relayout |=
            self.row_axis
                .adopt_donors(&row_orphans, &self.row_leaf, &self.definition.rows, source);
        self.relayout |= self.col_axis.adopt_donors(
            &col_orphans,
            &self.col_leaf,
            &self.definition.columns,
            source,
        );
        moved || self.relayout
    }

    /// Reads the headers again; a changed header changes the output labels.
    /// Calculated fields keep their names, after the source's headers.
    pub(crate) fn update_headers(&mut self, source: &impl PivotSource) {
        let groups = Rc::clone(&self.groups);
        let grouped = GroupedSource::new(source, &groups);
        for (field, header) in self.headers.iter_mut().enumerate().take(grouped.width()) {
            let current = grouped.header(field);
            if *header != current {
                *header = current;
                self.relayout = true;
            }
        }
    }

    fn add_row(&mut self, row: usize, source: &impl PivotSource) {
        if self.enter_row(row, source, false) {
            self.apply_row(row, true, PairLevels::Every);
        }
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
        self.relayout |= row_changed || col_changed;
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
    /// compare the item text the output shows. Inlined into the build loop,
    /// as it was before the refilter pass became one more caller.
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
    fn update_values(&mut self, row: usize, source: &impl PivotSource) -> RowUpdate {
        let (row_leaf, col_leaf) = (self.row_leaf[row], self.col_leaf[row]);
        let values = self.definition.values.len();
        if values > IN_PLACE_VALUES || row_leaf == NO_GROUP || !self.passes_filters(row, source) {
            return RowUpdate::Skipped;
        }
        if self.read_keys(row, source).is_err() {
            // The caller's `add_row` reads the keys again and records the error.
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
        self.replace_contributions(row, &contributions[..values]);
        RowUpdate::InPlace
    }

    /// Swaps `row`'s recorded contributions for `contributions` in every
    /// pair on its paths, then records them.
    fn replace_contributions(&mut self, row: usize, contributions: &[(u8, u64)]) {
        let mut row_path = std::mem::take(&mut self.row_path);
        let mut col_path = std::mem::take(&mut self.col_path);
        self.row_axis.path(self.row_leaf[row], &mut row_path);
        self.col_axis.path(self.col_leaf[row], &mut col_path);
        let values = self.definition.values.len();
        for &row_group in &row_path {
            for &col_group in &col_path {
                self.replace_pair_contributions(row, (row_group, col_group), contributions);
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
        if !self.relayout {
            self.changed_pairs.push((row_group, col_group));
        }
    }

    /// Enters `row`, whose keys the filter check left in `self.keys` free
    /// of errors, without a second read.
    fn enter_checked_row(&mut self, row: usize, source: &impl PivotSource) {
        if self.enter_row(row, source, true) {
            self.apply_row(row, true, PairLevels::Every);
        }
    }

    fn remove_row(&mut self, row: usize) {
        if self.key_errors.remove(&(row as u32)).is_some() {
            return;
        }
        if self.row_leaf[row] == NO_GROUP {
            return;
        }
        self.apply_row(row, false, PairLevels::Every);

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
    pub(super) fn apply_row(&mut self, row: usize, adding: bool, levels: PairLevels) {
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
        // A relayout writes every group; retaining per-row changes during a
        // build would otherwise grow with the source.
        if !self.relayout {
            self.changed_pairs.push((row_group, col_group));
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
