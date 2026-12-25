//! An incremental cache of one pivot table; the `PIVOTBY` formula has none. For each source row it
//! keeps the row and column group it belongs to and the values it contributed, and for every pair
//! of groups, at every level, one partial aggregate per value field. An edit takes the old
//! contribution of each edited row out and adds the new one in every pair on the row's paths, so
//! its cost does not depend on the source size. SUM and AVERAGE keep an exact sum, so removals do
//! not drift from a fresh build. MIN, MAX and DISTINCTCOUNT keep a counted ordered multiset, so
//! removing an extreme reads the next one without a scan of the source rows. Group keys and their
//! order come from [`crate::eval::analysis::grouping`], which `GROUPBY` and `PIVOTBY` share.

use std::collections::BTreeMap;
use std::rc::Rc;

use rustc_hash::FxHashMap;

use super::axis::{Axis, NO_GROUP, ROOT};
use super::calc::CalcFormula;
use super::grouping::{FieldGroup, GroupedSource};
use super::layout::{page_words, report_filters};
use super::plan::{text_bytes, value_bytes, Aggregation, PivotDefinition, PivotValue};
use super::source::{field_name_ref, item_label, same_name, PivotSource};
use super::totals::{Partial, TextIds, CONTRIBUTION_BLANK};
use super::update::{Changes, PairLevels};
use super::value_filters::Ranking;
use crate::types::{FormulaError, Value};

/// More groups give `#NUM!`.
pub(crate) const MAX_PIVOT_GROUPS: usize = 100_000;

/// The groups and aggregates of one pivot table. The output cells are read from it on demand. The
/// module docs say what an edit costs.
pub(crate) struct PivotCache {
    pub(super) headers: Vec<Value>,
    pub(super) row_axis: Axis,
    pub(super) col_axis: Axis,
    /// The leaf group of each source row, or `NO_GROUP`.
    pub(super) row_leaf: Vec<u32>,
    pub(super) col_leaf: Vec<u32>,
    /// What each source row contributed to each value field, row-major.
    pub(super) contribution_kinds: Vec<u8>,
    pub(super) contribution_payloads: Vec<u64>,
    /// Rows whose key field holds an error; the first one is the pivot's error.
    pub(super) key_errors: BTreeMap<u32, FormulaError>,
    pub(super) texts: TextIds,
    /// Maps a row and column group to a slot; slot `s` owns partials `s * values .. (s + 1) *
    /// values`.
    pub(super) pairs: FxHashMap<u64, u32>,
    pub(super) pair_rows: Vec<u32>,
    pub(super) free_pairs: Vec<u32>,
    pub(super) partials: Vec<Partial>,
    /// These buffers for one row's keys, group paths and case fold are kept between rows, so a row
    /// update does not allocate.
    pub(super) keys: Vec<Value>,
    pub(super) row_path: Vec<u32>,
    pub(super) col_path: Vec<u32>,
    pub(super) folded: String,
    /// The source rows a value filter leaves out, by row; empty without value filters.
    pub(super) value_filtered: Vec<bool>,
    /// Without keep-lists, date ranges and label filters the filter test passes every row at once.
    pub(super) has_row_filters: bool,
    /// Field `source_width + g` reads grouping `g`, bound to the source the cache was built from.
    pub(super) groups: Rc<[FieldGroup]>,
    pub(super) source_width: usize,
    /// Where each output slot's aggregate is in `definition.values`; a measure or a calculated
    /// field has none.
    aggregated: Vec<Option<u32>>,
    /// A formula that does not parse is `None`.
    formulas: Vec<Option<ParsedField>>,
    /// Filters on fields off both axes, as indices into the definition's filters, in page order.
    pub(super) pages: Vec<usize>,
    /// How many source rows each report filter leaves out; with none it shows "(All)".
    pub(super) page_misses: Vec<u32>,
    /// The report filters each source row fails, as bits, `page_words` words per row; empty without
    /// report filters.
    pub(super) page_bits: Vec<u64>,
    /// Only a pivot with value filters has one.
    pub(super) ranking: Option<Box<Ranking>>,
    /// Measures are included here. `definition.values` holds only the aggregated value fields, so
    /// the row loops never skip a slot.
    pub(super) outputs: Vec<PivotValue>,
    pub(super) definition: PivotDefinition,
    #[cfg(test)]
    pub(crate) aggregate_updates: usize,
    #[cfg(test)]
    pub(crate) output_reads: std::cell::Cell<usize>,
}

/// Each operand has the slot in `definition.values` that sums its field.
struct ParsedField {
    formula: CalcFormula,
    sums: Vec<u32>,
}

/// A cache keeps each plain value field's aggregate, then a SUM of each field a calculated field
/// reads, as Excel evaluates calculated fields on sums.
struct ValuePlan {
    values: Vec<PivotValue>,
    aggregated: Vec<Option<u32>>,
    formulas: Vec<Option<ParsedField>>,
}

impl ValuePlan {
    /// Calculated fields resolve names against the source `headers` without case. A formula that
    /// does not parse has no plan, and its cells show `#NAME?`.
    fn new(definition: &PivotDefinition, headers: &[Value]) -> Self {
        let mut values: Vec<PivotValue> = Vec::new();
        let first_calculated = headers.len() + definition.groups.len();
        let aggregated = definition
            .values
            .iter()
            .map(|value| {
                (value.measure.is_none() && value.calculated(first_calculated).is_none()).then(
                    || {
                        values.push(value.clone());
                        (values.len() - 1) as u32
                    },
                )
            })
            .collect();

        let mut resolve = |name: &str| {
            (0..headers.len())
                .find(|&field| same_name(&field_name_ref(&headers[field], field), name))
        };

        let formulas = definition
            .calculated
            .iter()
            .map(|field| {
                let formula = CalcFormula::parse(&field.formula, &mut resolve).ok()?;
                let sums = formula
                    .operands()
                    .iter()
                    .map(|&operand| sum_slot(&mut values, operand))
                    .collect();
                Some(ParsedField { formula, sums })
            })
            .collect();

        Self {
            values,
            aggregated,
            formulas,
        }
    }
}

/// Adds a slot when none sums `field`.
fn sum_slot(values: &mut Vec<PivotValue>, field: usize) -> u32 {
    let found = values
        .iter()
        .position(|value| value.field == field && value.aggregation == Aggregation::Sum);
    let slot = found.unwrap_or_else(|| {
        values.push(PivotValue {
            field,
            aggregation: Aggregation::Sum,
            name: None,
            measure: None,
            show_as: None,
        });
        values.len() - 1
    });
    slot as u32
}

pub(super) fn pair_key(row_group: u32, col_group: u32) -> u64 {
    (u64::from(row_group) << 32) | u64::from(col_group)
}

const fn pair_groups(key: u64) -> (u32, u32) {
    ((key >> 32) as u32, key as u32)
}

/// A build has these while it rolls the levels up.
struct SlotPair {
    row_group: u32,
    col_group: u32,
    slot: u32,
}

impl PivotCache {
    pub(crate) fn values(&self) -> &[PivotValue] {
        &self.outputs
    }

    /// Excel heads a measure column without a custom caption with the measure's name.
    pub(crate) fn name_measures(&mut self, mut name_of: impl FnMut(&str) -> Option<String>) {
        for value in &mut self.outputs {
            if value.name.is_none() {
                value.name = value.measure.as_deref().and_then(&mut name_of);
            }
        }
    }

    /// The definition has no measure values.
    pub(crate) const fn definition(&self) -> &PivotDefinition {
        &self.definition
    }

    pub(crate) fn group_depth(&self, on_rows: bool, group: u32) -> usize {
        self.axis(on_rows).groups[group as usize].depth as usize
    }

    /// Gives the label of the group's ancestor at a level below its depth, `Total` at its own
    /// depth, and blank past it.
    pub(crate) fn path_label(&self, on_rows: bool, group: u32, level: usize) -> Value {
        let label = self.axis(on_rows).level_label(group, level);
        if level < self.group_depth(on_rows, group) {
            self.shown_label(on_rows, level, label)
        } else {
            label
        }
    }

    /// A grouped field's item shows its text, any other key as it is.
    pub(super) fn shown_label(&self, on_rows: bool, level: usize, key: Value) -> Value {
        let fields = if on_rows {
            &self.definition.rows
        } else {
            &self.definition.columns
        };
        match fields.get(level) {
            Some(&field) => item_label(&self.groups, self.source_width, field, key),
            None => key,
        }
    }

    pub(super) const fn axis(&self, on_rows: bool) -> &Axis {
        if on_rows {
            &self.row_axis
        } else {
            &self.col_axis
        }
    }

    /// Fails with `#REF!` when a field is past the source width, and with `#NUM!` as soon as the
    /// groups pass [`MAX_PIVOT_GROUPS`], before memory grows further. With value filters, an
    /// unfiltered twin ranks the items and stays for later edits (see [`Self::update`]), and the
    /// cache leaves out the rows of hidden items, so totals count only the items shown, as in
    /// Excel.
    pub(crate) fn build(
        definition: &PivotDefinition,
        source: &impl PivotSource,
    ) -> Result<Self, FormulaError> {
        if definition
            .max_field()
            .is_some_and(|field| field >= source.width())
        {
            return Err(FormulaError::Ref);
        }

        let mut bound = definition.groups.clone();
        for group in &mut bound {
            group.bind(source);
        }

        let groups: Rc<[FieldGroup]> = bound.into();
        let resolved = definition.with_grouped_fields(source.width());
        // A pivot without grouped fields reads its source directly: the wrapper's field check costs
        // a few percent on every source read.
        if groups.is_empty() {
            return Self::build_filtered(&resolved, source, groups);
        }

        Self::build_filtered(
            &resolved,
            &GroupedSource::new(source, &groups),
            Rc::clone(&groups),
        )
    }

    /// With value filters, an unfiltered twin finds the rows they hide.
    fn build_filtered(
        definition: &PivotDefinition,
        source: &impl PivotSource,
        groups: Rc<[FieldGroup]>,
    ) -> Result<Self, FormulaError> {
        if definition.value_filters.is_empty() {
            return Self::build_leaving_out(definition, source, groups, Vec::new());
        }
        let mut unfiltered = definition.clone();
        unfiltered.value_filters.clear();
        // The twin only ranks: it shows no output, so it needs no report filters.
        unfiltered.options.report_filter_rows = false;
        let twin = Self::build_leaving_out(&unfiltered, source, Rc::clone(&groups), Vec::new())?;
        let hidden = twin.hidden_groups(&definition.value_filters);
        let left_out = (0..twin.row_leaf.len())
            .map(|row| twin.left_out(row, &hidden))
            .collect();
        let mut cache = Self::build_leaving_out(definition, source, groups, left_out)?;
        cache.ranking = Some(Box::new(Ranking { twin, hidden }));
        Ok(cache)
    }

    /// Leaves out the source rows marked in `value_filtered`. The definition's grouped fields are
    /// numbered after the source's.
    fn build_leaving_out(
        requested: &PivotDefinition,
        source: &impl PivotSource,
        groups: Rc<[FieldGroup]>,
        value_filtered: Vec<bool>,
    ) -> Result<Self, FormulaError> {
        let rows = source.rows();
        let source_width = source.width() - groups.len();
        let mut headers: Vec<Value> = (0..source.width())
            .map(|field| source.header(field))
            .collect();
        let plan = ValuePlan::new(requested, &headers[..source_width]);
        headers.extend(
            requested
                .calculated
                .iter()
                .map(|field| Value::text(field.name.as_str())),
        );
        let outputs = requested.values.clone();
        let mut definition = requested.clone();
        definition.values = plan.values;
        let values = definition.values.len();
        let mut cache = Self {
            headers,
            row_axis: Axis::new(definition.rows.len()),
            col_axis: Axis::new(definition.columns.len()),
            row_leaf: vec![NO_GROUP; rows],
            col_leaf: vec![NO_GROUP; rows],
            contribution_kinds: vec![CONTRIBUTION_BLANK; rows * values],
            contribution_payloads: vec![0; rows * values],
            key_errors: BTreeMap::new(),
            texts: TextIds::default(),
            pairs: FxHashMap::default(),
            pair_rows: Vec::new(),
            free_pairs: Vec::new(),
            partials: Vec::new(),
            keys: Vec::with_capacity(definition.rows.len().max(definition.columns.len())),
            row_path: Vec::new(),
            col_path: Vec::new(),
            folded: String::new(),
            value_filtered,
            has_row_filters: definition.has_row_filters(),
            groups,
            source_width,
            aggregated: plan.aggregated,
            formulas: plan.formulas,
            pages: report_filters(&definition),
            page_misses: Vec::new(),
            page_bits: Vec::new(),
            ranking: None,
            outputs,
            definition,
            #[cfg(test)]
            aggregate_updates: 0,
            #[cfg(test)]
            output_reads: std::cell::Cell::new(0),
        };
        cache.page_misses = vec![0; cache.pages.len()];
        cache.page_bits = vec![0; rows * page_words(cache.pages.len())];

        // Report filters have their own pass, so the grouping loop is the same with or without
        // them.
        if !cache.pages.is_empty() {
            for row in 0..rows {
                cache.track_pages(row, source);
            }
        }
        // The first layout reads every pair, so a build records none.
        let mut changes = Changes::Layout;
        for row in 0..rows {
            if cache.enter_row(row, source, false, &mut changes) {
                cache.apply_row(row, true, PairLevels::Leaf, &mut changes);
            }
            if cache.group_count() > MAX_PIVOT_GROUPS {
                return Err(FormulaError::Num);
            }
        }
        cache.roll_up();
        Ok(cache)
    }

    /// A pair without rows or a measure is blank, and a calculated field whose formula does not
    /// parse is `#NAME?`.
    pub(super) fn slot_value(&self, slot: usize, groups: (u32, u32)) -> Value {
        let Some(value) = self.outputs.get(slot) else {
            return Value::Blank;
        };
        let Some(&pair) = self.pairs.get(&pair_key(groups.0, groups.1)) else {
            return Value::Blank;
        };
        let base = pair as usize * self.definition.values.len();
        if let Some(calculated) = value.calculated(self.source_width + self.groups.len()) {
            let Some(Some(parsed)) = self.formulas.get(calculated) else {
                return Value::Error(FormulaError::Name);
            };
            let sum_of = |&sum: &u32| self.partials[base + sum as usize].result(Aggregation::Sum);
            return parsed
                .formula
                .evaluate(&|operand| parsed.sums.get(operand).map_or(Value::Blank, sum_of));
        }
        match self.aggregated.get(slot) {
            Some(&Some(aggregated)) => {
                self.partials[base + aggregated as usize].result(value.aggregation)
            }
            _ => Value::Blank,
        }
    }

    /// Adds the aggregates of every leaf pair to the pairs of all their ancestor groups: first up
    /// the row axis for each leaf column group, then up the column axis for every row group. Each
    /// pair merges into its parent pair once, where adding each row to every pair on its paths
    /// updates `levels × levels` pairs per row.
    fn roll_up(&mut self) {
        let mut row_level: Vec<SlotPair> = self
            .pairs
            .iter()
            .map(|(&key, &slot)| {
                let (row_group, col_group) = pair_groups(key);
                SlotPair {
                    row_group,
                    col_group,
                    slot,
                }
            })
            .collect();
        let mut leaf_columns = Vec::with_capacity(row_level.len());
        while row_level.first().is_some_and(|pair| pair.row_group != ROOT) {
            let parents = self.merge_level(&row_level, true);
            leaf_columns.append(&mut row_level);
            row_level = parents;
        }
        leaf_columns.append(&mut row_level);

        let mut col_level = leaf_columns;
        while col_level.first().is_some_and(|pair| pair.col_group != ROOT) {
            col_level = self.merge_level(&col_level, false);
        }
    }

    /// Merges each pair of `level`, whose groups on the rolled axis share one depth, into the pair
    /// with the parent group on that axis. Returns the pairs this created.
    fn merge_level(&mut self, level: &[SlotPair], on_rows: bool) -> Vec<SlotPair> {
        let values = self.definition.values.len();
        let mut created = Vec::new();
        for pair in level {
            let (row_parent, col_parent) = if on_rows {
                (
                    self.row_axis.groups[pair.row_group as usize].parent,
                    pair.col_group,
                )
            } else {
                (
                    pair.row_group,
                    self.col_axis.groups[pair.col_group as usize].parent,
                )
            };
            let rows = self.pair_rows[pair.slot as usize];
            let target = if let Some(&target) = self.pairs.get(&pair_key(row_parent, col_parent)) {
                self.pair_rows[target as usize] += rows;
                target
            } else {
                let target = self.new_pair(row_parent, col_parent, rows);
                created.push(SlotPair {
                    row_group: row_parent,
                    col_group: col_parent,
                    slot: target,
                });
                target
            };
            let (from, to) = (pair.slot as usize * values, target as usize * values);
            for index in 0..values {
                let partial = std::mem::take(&mut self.partials[from + index]);
                self.partials[to + index].merge(&partial);
                self.partials[from + index] = partial;
            }
        }

        created
    }

    pub(super) const fn group_count(&self) -> usize {
        self.row_axis.live + self.col_axis.live
    }

    /// The error is a key error in the source, or too many groups.
    pub(crate) fn error(&self) -> Option<FormulaError> {
        if let Some((_, &error)) = self.key_errors.first_key_value() {
            return Some(error);
        }
        (self.group_count() > MAX_PIVOT_GROUPS).then_some(FormulaError::Num)
    }

    pub(crate) fn retained_bytes(&self) -> usize {
        size_of::<Self>()
            + self.row_axis.retained_bytes()
            + self.col_axis.retained_bytes()
            + (self.row_leaf.capacity() + self.col_leaf.capacity()) * size_of::<u32>()
            + self.contribution_kinds.capacity()
            + self.contribution_payloads.capacity() * size_of::<u64>()
            + self.key_errors.len() * (size_of::<u32>() + size_of::<FormulaError>())
            + self.texts.retained_bytes()
            + self.pairs.capacity() * (size_of::<u64>() + size_of::<u32>() + 1)
            + (self.pair_rows.capacity() + self.free_pairs.capacity()) * size_of::<u32>()
            + self.partials.capacity() * size_of::<Partial>()
            + self
                .partials
                .iter()
                .map(Partial::retained_bytes)
                .sum::<usize>()
            + self.headers.capacity() * size_of::<Value>()
            + text_bytes(&self.headers)
            + self.definition.retained_bytes()
            + value_bytes(&self.outputs)
            + self.keys.capacity() * size_of::<Value>()
            + (self.row_path.capacity() + self.col_path.capacity()) * size_of::<u32>()
            + self.folded.capacity()
            + self.page_misses.capacity() * size_of::<u32>()
            + self.page_bits.capacity() * size_of::<u64>()
            + self.pages.capacity() * size_of::<usize>()
            + self.ranking.as_ref().map_or(0, |ranking| {
                ranking.twin.retained_bytes()
                    + ranking.hidden.rows.capacity()
                    + ranking.hidden.columns.capacity()
            })
    }
}
