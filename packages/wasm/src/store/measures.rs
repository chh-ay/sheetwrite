//! Measures of the data model in model pivots. Core sends them with the
//! relationships (`setRelationships`), so they share its storage; see
//! [`Relationship::is_measure`]. Each measure is a DAX formula ([`crate::dax`]),
//! evaluated in the filter context of each pivot cell.
//!
//! A cell's context is one level per row item, column item and report
//! filter. The base table's rows under every level are the cell's rows in
//! the pivot cache. Another table, or a context that `CALCULATE` changed,
//! finds its rows here: from the cache's groups when a `CALCULATE` only
//! removes inner axis levels of the base table, otherwise from a sorted
//! index of the table's rows by their items at the levels that apply.

use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use rustc_hash::{FxHashMap, FxHasher};

use super::relationships::{ColumnRef, Relationship};
use super::CellStore;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::dax::bind::{MeasureSource, Program};
use crate::dax::eval::Evaluator;
use crate::dax::filter::{CellFilter, CellIdentity, RowSet, ValueKey};
use crate::dax::model::{Activation, ColumnId, Model, Route, TableIndex};
use crate::eval::analysis::grouping::{key_part, KeyPart};
use crate::pivot::{AncestorRows, MeasureCell, PivotCache, PivotLayout};
use crate::types::{FormulaError, Value};

/// Where one level of a pivot cell's context comes from.
#[derive(Clone, Copy, Debug)]
enum LevelPlace {
    /// Axis level `level` of the rows (`on_rows`) or the columns.
    Axis { on_rows: bool, level: usize },
    /// Report filter `index` of the definition.
    Filter { index: usize },
}

/// One level of a pivot cell's context, with the model column it filters.
#[derive(Clone, Copy, Debug)]
struct Level {
    place: LevelPlace,
    column: ColumnId,
}

/// A key for the rows of one table under some levels, shared by every
/// cell of an update.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct IndexKey {
    table: TableIndex,
    levels: u64,
    activation: Activation,
}

/// The rows of one table that pass the report filters among some levels,
/// with their keys at the axis levels among them, ordered so that a cell's
/// rows are one run.
#[derive(Debug, Default)]
struct RelatedRows {
    /// The axis levels, in level order.
    axis: Vec<Level>,
    /// Data rows of the table that pass the filters and have no key error.
    rows: Vec<u32>,
    /// `axis.len()` keys per entry of `rows`, row-major.
    keys: Vec<KeyPart>,
    /// The axis levels a cell at `depths` constrains, as indices into `axis`.
    active: Vec<usize>,
    /// One entry per row: the 32-bit hash of its keys at `active` above its
    /// index into `rows`, sorted.
    order: Vec<u64>,
    depths: Option<CellDepths>,
}

/// The row and column depths of a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CellDepths {
    rows: usize,
    columns: usize,
}

/// The depths of a pivot cache's group pair whose rows a `CALCULATE`
/// that removes only inner axis levels reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AxisDepths {
    rows: u32,
    columns: u32,
}

/// One level of a context and the route from an indexed table to it.
#[derive(Debug)]
struct LevelRoute {
    level: Level,
    route: Route,
}

impl RelatedRows {
    fn active_keys(&self, index: usize) -> impl Iterator<Item = &KeyPart> {
        let start = index * self.axis.len();
        self.active
            .iter()
            .map(move |&level| &self.keys[start + level])
    }

    /// Orders the rows by the hash of the levels that cells at `depths`
    /// constrain.
    fn sort_for(&mut self, depths: CellDepths) {
        if self.depths == Some(depths) {
            return;
        }
        self.depths = Some(depths);
        let active: Vec<usize> = (0..self.axis.len())
            .filter(|&index| match self.axis[index].place {
                LevelPlace::Axis {
                    on_rows: true,
                    level,
                } => level < depths.rows,
                LevelPlace::Axis {
                    on_rows: false,
                    level,
                } => level < depths.columns,
                LevelPlace::Filter { .. } => false,
            })
            .collect();
        if active == self.active && !self.order.is_empty() {
            return;
        }
        self.active = active;
        let mut order: Vec<u64> = (0..self.rows.len())
            .map(|index| {
                (u64::from(keys_hash(self.active_keys(index))) << 32)
                    | u64::from(u32_from_usize(index))
            })
            .collect();
        order.sort_unstable();
        self.order = order;
    }

    /// The rows whose keys at the active levels are `wanted`, ascending.
    fn find(&self, wanted: &[KeyPart]) -> Rc<[u32]> {
        let hash = u64::from(keys_hash(wanted.iter()));
        let start = self.order.partition_point(|&entry| entry >> 32 < hash);
        let mut found: Vec<u32> = self.order[start..]
            .iter()
            .take_while(|&&entry| entry >> 32 == hash)
            .map(|&entry| usize_from_u32(low_half(entry)))
            .filter(|&index| self.active_keys(index).eq(wanted.iter()))
            .map(|index| self.rows[index])
            .collect();
        found.sort_unstable();
        found.into()
    }
}

/// The low 32 bits of an order entry: an index into `rows`.
const fn low_half(entry: u64) -> u32 {
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "keeps the low 32 bits on purpose"
    )]
    let low = entry as u32;
    low
}

fn keys_hash<'a>(keys: impl Iterator<Item = &'a KeyPart>) -> u32 {
    let mut hasher = FxHasher::default();
    for key in keys {
        key.hash(&mut hasher);
    }
    low_half(hasher.finish())
}

/// The current cell of an update.
#[derive(Debug)]
struct CurrentCell {
    /// The cell's row and column groups; [`NO_CELL`] before the first.
    groups: (u32, u32),
    rows: Rc<[u32]>,
    /// The levels that filter the cell: every report filter, and on each
    /// axis the levels above the cell's depth. A context that keeps these
    /// sees the cell's own rows.
    constraining: u64,
}

/// The groups of no cell: a pivot never has `u32::MAX` groups on an axis.
const NO_CELL: (u32, u32) = (u32::MAX, u32::MAX);

/// The cell filter of a model pivot: its levels, and the current cell's
/// items at them. Without a cache it is the filter of no cell, which a
/// calculated column's rows are evaluated in: no level filters a table.
pub(crate) struct PivotCells<'p, 'm> {
    model: &'p Model<'m>,
    cache: Option<&'p PivotCache>,
    base: TableIndex,
    levels: Vec<Level>,
    current: RefCell<CurrentCell>,
    indexes: RefCell<FxHashMap<IndexKey, RelatedRows>>,
    /// The cache's rows grouped at kept depths, one entry per pair met.
    ancestors: RefCell<Vec<AncestorRows>>,
}

/// More levels than a context's bit set holds; such a pivot's measures show
/// `#VALUE!`.
const MAX_LEVELS: usize = 64;

impl<'p, 'm> PivotCells<'p, 'm> {
    fn new(
        model: &'p Model<'m>,
        cache: &'p PivotCache,
        base: TableIndex,
        fields: &[ColumnRef],
    ) -> Result<Self, FormulaError> {
        let definition = cache.definition();
        let column_of = |field: usize| {
            fields
                .get(field)
                .and_then(|reference| model.column_by_ref(reference))
                .ok_or(FormulaError::Ref)
        };
        let mut levels = Vec::new();
        for (on_rows, axis) in [(true, &definition.rows), (false, &definition.columns)] {
            for (level, &field) in axis.iter().enumerate() {
                levels.push(Level {
                    place: LevelPlace::Axis { on_rows, level },
                    column: column_of(field)?,
                });
            }
        }
        for (index, filter) in definition.filters.iter().enumerate() {
            levels.push(Level {
                place: LevelPlace::Filter { index },
                column: column_of(filter.field)?,
            });
        }
        if levels.len() > MAX_LEVELS {
            return Err(FormulaError::Value);
        }
        Ok(Self {
            model,
            cache: Some(cache),
            base,
            levels,
            current: RefCell::new(CurrentCell {
                groups: NO_CELL,
                rows: Rc::from([]),
                constraining: 0,
            }),
            indexes: RefCell::new(FxHashMap::default()),
            ancestors: RefCell::new(Vec::new()),
        })
    }

    /// The filter of no cell, over `model` with `base` as its base table:
    /// a calculated column of `base` is evaluated in it, so no level
    /// filters a table.
    pub(crate) fn no_cell(model: &'p Model<'m>, base: TableIndex) -> Self {
        Self {
            model,
            cache: None,
            base,
            levels: Vec::new(),
            current: RefCell::new(CurrentCell {
                groups: NO_CELL,
                rows: Rc::from([]),
                constraining: 0,
            }),
            indexes: RefCell::new(FxHashMap::default()),
            ancestors: RefCell::new(Vec::new()),
        }
    }

    /// The label of `group`'s item at `depth` on the row axis (`on_rows`) or
    /// the column axis; BLANK without a cache, which has no levels.
    fn label(&self, on_rows: bool, group: u32, depth: usize) -> Value {
        self.cache.map_or(Value::Blank, |cache| {
            cache.path_label(on_rows, group, depth)
        })
    }

    /// Makes `cell` the current cell; `true` when its groups changed.
    fn enter(&self, cell: &MeasureCell<'_>) -> bool {
        let mut current = self.current.borrow_mut();
        if current.groups == cell.groups {
            return false;
        }
        current.groups = cell.groups;
        current.rows = base_rows(cell.rows, self.model.table(self.base).rows).into();
        current.constraining = self.constraining(self.depths_of(cell.groups));
        true
    }

    fn bits(&self, keep: impl Fn(&Level) -> bool) -> u64 {
        self.levels
            .iter()
            .enumerate()
            .filter(|(_, level)| keep(level))
            .fold(0, |bits, (index, _)| bits | 1 << index)
    }

    /// The levels that filter a cell at `depths`; see
    /// [`CurrentCell::constraining`].
    fn constraining(&self, depths: CellDepths) -> u64 {
        self.bits(|candidate| match candidate.place {
            LevelPlace::Axis {
                on_rows: true,
                level,
            } => level < depths.rows,
            LevelPlace::Axis {
                on_rows: false,
                level,
            } => level < depths.columns,
            LevelPlace::Filter { .. } => true,
        })
    }

    fn depths(&self) -> CellDepths {
        self.depths_of(self.current.borrow().groups)
    }

    fn depths_of(&self, groups: (u32, u32)) -> CellDepths {
        self.cache.map_or(
            CellDepths {
                rows: 0,
                columns: 0,
            },
            |cache| CellDepths {
                rows: cache.group_depth(true, groups.0),
                columns: cache.group_depth(false, groups.1),
            },
        )
    }

    /// The axis depths kept when `kept` holds every report filter and, on
    /// each axis, the levels above some depth; `None` otherwise.
    fn kept_depths(&self, kept: u64) -> Option<AxisDepths> {
        let filters_kept = self.levels.iter().enumerate().all(|(index, level)| {
            matches!(level.place, LevelPlace::Axis { .. }) || kept & 1 << index != 0
        });
        if !filters_kept {
            return None;
        }
        let definition = self.cache?.definition();
        Some(AxisDepths {
            rows: self.kept_axis_depth(kept, true, definition.rows.len())?,
            columns: self.kept_axis_depth(kept, false, definition.columns.len())?,
        })
    }

    /// The depth of one axis above which `kept` holds every level and from
    /// which it holds none; `None` when a kept level follows a removed one.
    fn kept_axis_depth(&self, kept: u64, on_rows: bool, width: usize) -> Option<u32> {
        let mut depth = None;
        for (index, level) in self.levels.iter().enumerate() {
            let LevelPlace::Axis {
                on_rows: axis,
                level: position,
            } = level.place
            else {
                continue;
            };
            let is_kept = kept & 1 << index != 0;
            match (axis == on_rows, depth, is_kept) {
                (true, None, false) => depth = Some(position),
                (true, Some(_), true) => return None,
                (false, _, _) | (true, None, true) | (true, Some(_), false) => {}
            }
        }
        Some(u32_from_usize(depth.unwrap_or(width)))
    }

    /// The base rows of the cell's ancestor pair at kept depths `keep`.
    fn ancestor_rows(&self, keep: AxisDepths) -> Rc<[u32]> {
        let Some(cache) = self.cache else {
            return Rc::from([]);
        };
        let groups = self.current.borrow().groups;
        let depth = self.depths();
        let depths = (
            keep.rows.min(u32_from_usize(depth.rows)),
            keep.columns.min(u32_from_usize(depth.columns)),
        );
        let mut ancestors = self.ancestors.borrow_mut();
        let entry = ancestors
            .iter()
            .position(|grouped| grouped.depths() == depths)
            .unwrap_or_else(|| {
                ancestors.push(cache.ancestor_rows(depths));
                ancestors.len() - 1
            });
        let count = self.model.table(self.base).rows;
        ancestors[entry].run(cache, groups).map_or_else(
            || Rc::from([]),
            |run| base_rows(ancestors[entry].rows(run), count).into(),
        )
    }

    /// The rows of `table` that pass the report filters among `levels`,
    /// with their keys at the axis levels among them.
    fn build_index(&self, key: IndexKey) -> Result<RelatedRows, FormulaError> {
        let mut related = RelatedRows::default();
        let mut routes = Vec::new();
        for (index, level) in self.levels.iter().enumerate() {
            if key.levels & 1 << index == 0 {
                continue;
            }
            let route = self
                .model
                .route(key.table, level.column.table, key.activation)
                .ok_or(FormulaError::Ref)?;
            routes.push(LevelRoute {
                level: *level,
                route,
            });
        }
        let mut folded = String::new();
        for row in 0..self.model.table(key.table).rows {
            let start = related.keys.len();
            if self.index_row(row, &routes, &mut related.keys, &mut folded) {
                related.rows.push(row);
            } else {
                related.keys.truncate(start);
            }
        }
        related.axis = routes
            .iter()
            .map(|entry| entry.level)
            .filter(|level| matches!(level.place, LevelPlace::Axis { .. }))
            .collect();
        Ok(related)
    }

    /// Appends `row`'s keys at the axis levels of `routes` to `keys`; `false`
    /// when a report filter drops the row or a key is an error.
    fn index_row(
        &self,
        row: u32,
        routes: &[LevelRoute],
        keys: &mut Vec<KeyPart>,
        folded: &mut String,
    ) -> bool {
        let Some(definition) = self.cache.map(PivotCache::definition) else {
            return false;
        };
        routes.iter().all(|LevelRoute { level, route }| {
            let value = match self.model.follow(route, row) {
                Ok(Some(target)) => self.model.value(level.column, target),
                Ok(None) => Value::Blank,
                Err(error) => Value::Error(error),
            };
            match level.place {
                LevelPlace::Filter { index } => definition.filters[index].keeps(&value, folded),
                LevelPlace::Axis { .. } => key_part(&value).map(|part| keys.push(part)).is_ok(),
            }
        })
    }

    /// The current cell's keys at the active axis levels of `related`;
    /// `None` when a label is an error, which no row matches.
    fn wanted(&self, related: &RelatedRows) -> Option<Vec<KeyPart>> {
        let groups = self.current.borrow().groups;
        related
            .active
            .iter()
            .map(|&index| match related.axis[index].place {
                LevelPlace::Axis { on_rows, level } => {
                    let group = if on_rows { groups.0 } else { groups.1 };
                    key_part(&self.label(on_rows, group, level)).ok()
                }
                LevelPlace::Filter { .. } => None,
            })
            .collect()
    }
}

/// The rows of a cell that are base rows: the cache's rows after the base
/// table's `count` data rows are item combinations (see `model_items`),
/// which no table holds. `rows` ascend.
fn base_rows(rows: &[u32], count: u32) -> &[u32] {
    &rows[..rows.partition_point(|&row| row < count)]
}

impl CellFilter for PivotCells<'_, '_> {
    fn all_levels(&self) -> u64 {
        self.bits(|_| true)
    }

    fn levels_of(&self, removed: impl Fn(ColumnId) -> bool) -> u64 {
        self.bits(|level| removed(level.column))
    }

    fn rows(
        &self,
        table: TableIndex,
        kept: u64,
        activation: Activation,
    ) -> Result<Option<RowSet>, FormulaError> {
        let reached = self.bits(|level| {
            self.model
                .route(table, level.column.table, activation)
                .is_some()
        });
        let levels = kept & reached;
        if levels == 0 {
            return Ok(None);
        }
        if table == self.base && activation == Activation::MODEL {
            let own_rows = {
                let current = self.current.borrow();
                let constraining = reached & current.constraining;
                (kept & constraining == constraining).then(|| Rc::clone(&current.rows))
            };
            if let Some(rows) = own_rows {
                return Ok(Some(RowSet::listed(rows)));
            }
            if let Some(keep) = self.kept_depths(kept) {
                return Ok(Some(RowSet::listed(self.ancestor_rows(keep))));
            }
        }
        let key = IndexKey {
            table,
            levels,
            activation,
        };
        if !self.indexes.borrow().contains_key(&key) {
            let built = self.build_index(key)?;
            self.indexes.borrow_mut().insert(key, built);
        }
        let depths = self.depths();
        let mut indexes = self.indexes.borrow_mut();
        let Some(related) = indexes.get_mut(&key) else {
            return Ok(None);
        };
        related.sort_for(depths);
        let rows = self
            .wanted(related)
            .map_or_else(|| Rc::from([]), |wanted| related.find(&wanted));
        Ok(Some(RowSet::listed(rows)))
    }

    fn admits_blank_row(&self, table: TableIndex, kept: u64, activation: Activation) -> bool {
        let groups = self.current.borrow().groups;
        let depths = self.depths();
        let blank = key_part(&Value::Blank).ok();
        let mut folded = String::new();
        self.levels.iter().enumerate().all(|(index, level)| {
            if kept & 1 << index == 0
                || self
                    .model
                    .route(table, level.column.table, activation)
                    .is_none()
            {
                return true;
            }
            match level.place {
                LevelPlace::Axis {
                    on_rows: true,
                    level: depth,
                } if depth < depths.rows => {
                    key_part(&self.label(true, groups.0, depth)).ok() == blank
                }
                LevelPlace::Axis {
                    on_rows: false,
                    level: depth,
                } if depth < depths.columns => {
                    key_part(&self.label(false, groups.1, depth)).ok() == blank
                }
                LevelPlace::Axis { .. } => true,
                LevelPlace::Filter { index } => self.cache.is_some_and(|cache| {
                    cache.definition().filters[index].keeps(&Value::Blank, &mut folded)
                }),
            }
        })
    }

    fn identity(&self, kept: u64) -> CellIdentity {
        let groups = self.current.borrow().groups;
        let depths = self.depths();
        let keys = self
            .levels
            .iter()
            .enumerate()
            .filter(|(index, _)| kept & 1 << index != 0)
            .filter_map(|(_, level)| match level.place {
                LevelPlace::Axis {
                    on_rows: true,
                    level: depth,
                } if depth < depths.rows => Some(ValueKey::of(&self.label(true, groups.0, depth))),
                LevelPlace::Axis {
                    on_rows: false,
                    level: depth,
                } if depth < depths.columns => {
                    Some(ValueKey::of(&self.label(false, groups.1, depth)))
                }
                LevelPlace::Axis { .. } => Some(None),
                LevelPlace::Filter { .. } => None,
            })
            .map(|key| key.unwrap_or(ValueKey::Blank))
            .collect();
        CellIdentity { keys }
    }
}

/// One measure value of a model pivot's output.
#[derive(Debug)]
pub(super) struct MeasureValue {
    /// The row and column groups of its cell.
    pub(super) groups: (u32, u32),
    /// The value field it fills.
    pub(super) slot: usize,
    /// Its row-major offset in the layout it was evaluated for.
    pub(super) offset: usize,
    pub(super) value: Value,
}

impl CellStore {
    /// The measure values of one model pivot's output. `fields` are the
    /// pivot's model fields. The cells show `#GETTING_DATA` until the DAX
    /// family is resident; its arrival recalculates the model pivots.
    pub(super) fn pivot_measure_cells(
        &self,
        cache: &PivotCache,
        layout: &PivotLayout,
        base: &str,
        fields: &[ColumnRef],
    ) -> Vec<MeasureValue> {
        if crate::families::is_resident(crate::families::Module::Dax) {
            return dax_measure_cells_family(self, cache, layout, base, fields);
        }
        let mut output = Vec::new();
        cache.visit_measure_cells(layout, &mut |cell: &MeasureCell<'_>| {
            output.push(MeasureValue {
                groups: cell.groups,
                slot: cell.slot,
                offset: cell.offset,
                value: Value::Error(FormulaError::Loading),
            });
        });
        output
    }
}

/// The DAX family's entry: [`CellStore::pivot_measure_cells`] once the
/// family is resident. The `_family` suffix keeps wasm-opt from inlining
/// it, so its visitor closure, and the evaluator that closure calls, stay
/// in the family.
#[inline(never)]
fn dax_measure_cells_family(
    store: &CellStore,
    cache: &PivotCache,
    layout: &PivotLayout,
    base: &str,
    fields: &[ColumnRef],
) -> Vec<MeasureValue> {
    let relationships = store
        .relationships
        .as_deref()
        .map_or(&[][..], Vec::as_slice);
    let model = Model::build(store, relationships);
    let mut program = Program::new(store.measure_sources());
    let prepared = store.prepare_measures(cache, &model, &mut program);
    let cells = model
        .table_by_id(base)
        .ok_or(FormulaError::Ref)
        .and_then(|table| PivotCells::new(&model, cache, table, fields));
    let mut evaluator = cells
        .as_ref()
        .ok()
        .map(|filter| Evaluator::new(&model, &program, filter));
    let mut output = Vec::new();
    cache.visit_measure_cells(layout, &mut |cell: &MeasureCell<'_>| {
        let value = match (&cells, evaluator.as_mut(), &prepared[cell.slot]) {
            (Err(error), _, _) | (Ok(_), _, Err(error)) => Value::Error(*error),
            (Ok(filter), Some(active), Ok(measure)) => measure_cell(filter, active, cell, *measure),
            (Ok(_), None, Ok(_)) => Value::Error(FormulaError::Ref),
        };
        output.push(MeasureValue {
            groups: cell.groups,
            slot: cell.slot,
            offset: cell.offset,
            value,
        });
    });
    output
}

impl CellStore {
    /// The measure index of each pivot value, bound with every measure it
    /// reaches, or the error a cell of it shows.
    fn prepare_measures(
        &self,
        cache: &PivotCache,
        model: &Model<'_>,
        program: &mut Program,
    ) -> Vec<Result<u32, FormulaError>> {
        cache
            .values()
            .iter()
            .map(|value| {
                let id = value.measure.as_deref().ok_or(FormulaError::Ref)?;
                let index = self
                    .measures()
                    .position(|measure| measure.id == id)
                    .map(u32_from_usize)
                    .ok_or(FormulaError::Ref)?;
                program
                    .bind_measure(model, index)
                    .map(|_| index)
                    .map_err(crate::dax::DaxError::formula_error)
            })
            .collect()
    }

    /// The measure with `id`, if core sent one.
    pub(super) fn measure_by_id(&self, id: &str) -> Option<&Relationship> {
        self.measures().find(|record| record.id == id)
    }

    fn measures(&self) -> impl Iterator<Item = &Relationship> {
        self.relationships
            .as_deref()
            .into_iter()
            .flatten()
            .filter(|record| record.is_measure())
    }

    /// Every measure as the DAX binder reads it, in [`CellStore::measures`] order.
    pub(crate) fn measure_sources(&self) -> Vec<MeasureSource> {
        self.measures()
            .map(|measure| MeasureSource {
                name: measure.to.column.as_str().into(),
                formula: measure.from.column.as_str().into(),
            })
            .collect()
    }
}

/// Measure `measure` in `cell`'s context, after moving `cells` to it.
fn measure_cell(
    cells: &PivotCells<'_, '_>,
    evaluator: &mut Evaluator<'_, '_, PivotCells<'_, '_>>,
    cell: &MeasureCell<'_>,
    measure: u32,
) -> Value {
    if cells.enter(cell) {
        evaluator.next_cell();
    }
    shown(evaluator.measure(measure))
}

/// A measure value as a pivot cell shows it: DAX's infinities and NaN,
/// which a cell cannot hold, as `#DIV/0!` and `#NUM!`.
fn shown(value: Value) -> Value {
    match value {
        Value::Number(number) if number.is_nan() => Value::Error(FormulaError::Num),
        Value::Number(number) if number.is_infinite() => Value::Error(FormulaError::DivZero),
        Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => {
            value
        }
    }
}
