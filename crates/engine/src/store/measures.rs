//! Measures of the data model in model pivots. A pivot cell's context is one level per row item,
//! column item and report filter. The base table's rows
//! under every level are the cell's rows in the pivot cache. Another table, or a context that
//! `CALCULATE` changed, finds its rows here: from the cache's groups when a `CALCULATE` only
//! removes inner axis levels of the base table, otherwise from a sorted index of the table's rows.

use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use rustc_hash::{FxHashMap, FxHasher};
use sheetwrite_document::ModelColumn;

use super::model_rows::ModelRows;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::dax::bind::{MeasureSource, Program};
use crate::dax::eval::Evaluator;
use crate::dax::filter::{CellFilter, CellIdentity, RowSet, ValueKey};
use crate::dax::model::{Activation, ColumnId, Model, Route, TableIndex};
use crate::eval::analysis::grouping::{key_part, KeyPart};
use crate::families::{is_resident, AwaitedModules, Module};
use crate::pivot::{AncestorRows, GroupPair, MeasureCell, PivotCache, PivotLayout};
use crate::types::{FormulaError, Value};

#[derive(Clone, Copy, Debug)]
enum LevelPlace {
    Axis { on_rows: bool, level: usize },
    Filter { index: usize },
}

#[derive(Clone, Copy, Debug)]
struct Level {
    place: LevelPlace,
    column: ColumnId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct IndexKey {
    table: TableIndex,
    levels: u64,
    activation: Activation,
}

/// The rows pass the report filters among some levels. They have their keys at the axis levels,
/// ordered so that a cell's rows are one run.
#[derive(Debug, Default)]
struct RelatedRows {
    axis: Vec<Level>,
    rows: Vec<u32>,
    /// Row-major, with `axis.len()` keys per entry of `rows`.
    keys: Vec<KeyPart>,
    active: Vec<usize>,
    /// The hash of a row's keys at `active` in the high 32 bits, its index into `rows` in the low
    /// ones; sorted.
    order: Vec<u64>,
    depths: Option<CellDepths>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CellDepths {
    rows: usize,
    columns: usize,
}

/// The depths that a `CALCULATE` keeps when it removes only inner axis levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AxisDepths {
    rows: u32,
    columns: u32,
}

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

#[derive(Debug)]
struct CurrentCell {
    /// It is [`NO_CELL`] before the first cell.
    groups: GroupPair,
    rows: Rc<[u32]>,
    /// The levels that filter the cell: every report filter, and on each axis the levels above the
    /// cell's depth. A context that keeps these sees the cell's own rows.
    constraining: u64,
}

/// A pivot never has `u32::MAX` groups on an axis.
const NO_CELL: GroupPair = GroupPair {
    row: u32::MAX,
    column: u32::MAX,
};

/// Without a cache it is the filter of no cell, in which a calculated column's rows are evaluated:
/// no level filters a table.
pub(crate) struct PivotCells<'p, 'm> {
    model: &'p Model<'m>,
    cache: Option<&'p PivotCache>,
    base: TableIndex,
    levels: Vec<Level>,
    current: RefCell<CurrentCell>,
    indexes: RefCell<FxHashMap<IndexKey, RelatedRows>>,
    ancestors: RefCell<Vec<AncestorRows>>,
}

/// A context's bit set holds no more; a pivot with more shows `#VALUE!` for its measures.
const MAX_LEVELS: usize = 64;

impl<'p, 'm> PivotCells<'p, 'm> {
    fn new(
        model: &'p Model<'m>,
        cache: &'p PivotCache,
        base: TableIndex,
        fields: &[ModelColumn],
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

    /// The label is BLANK without a cache, which has no levels.
    fn label(&self, on_rows: bool, group: u32, depth: usize) -> Value {
        self.cache.map_or(Value::Blank, |cache| {
            cache.path_label(on_rows, group, depth)
        })
    }

    /// Returns `true` when its groups changed.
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

    fn depths_of(&self, groups: GroupPair) -> CellDepths {
        self.cache.map_or(
            CellDepths {
                rows: 0,
                columns: 0,
            },
            |cache| CellDepths {
                rows: cache.group_depth(true, groups.row),
                columns: cache.group_depth(false, groups.column),
            },
        )
    }

    /// Returns the depths when `kept` holds every report filter and, on each axis, the levels above
    /// some depth; `None` otherwise.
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

    /// Returns `None` when a kept level follows a removed one.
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

    /// Returns `false` when a report filter drops the row or a key is an error.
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

    fn wanted(&self, related: &RelatedRows) -> Option<Vec<KeyPart>> {
        let groups = self.current.borrow().groups;
        related
            .active
            .iter()
            .map(|&index| match related.axis[index].place {
                LevelPlace::Axis { on_rows, level } => {
                    let group = if on_rows { groups.row } else { groups.column };
                    key_part(&self.label(on_rows, group, level)).ok()
                }
                LevelPlace::Filter { .. } => None,
            })
            .collect()
    }
}

/// The cache's rows after the base table's `count` data rows are item combinations (see
/// `model_items`), which no table holds. `rows` ascend.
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
                    key_part(&self.label(true, groups.row, depth)).ok() == blank
                }
                LevelPlace::Axis {
                    on_rows: false,
                    level: depth,
                } if depth < depths.columns => {
                    key_part(&self.label(false, groups.column, depth)).ok() == blank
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
                } if depth < depths.rows => {
                    Some(ValueKey::of(&self.label(true, groups.row, depth)))
                }
                LevelPlace::Axis {
                    on_rows: false,
                    level: depth,
                } if depth < depths.columns => {
                    Some(ValueKey::of(&self.label(false, groups.column, depth)))
                }
                LevelPlace::Axis { .. } => Some(None),
                LevelPlace::Filter { .. } => None,
            })
            .map(|key| key.unwrap_or(ValueKey::Blank))
            .collect();
        CellIdentity { keys }
    }
}

#[derive(Debug)]
pub(super) struct MeasureValue {
    pub(super) groups: GroupPair,
    pub(super) slot: usize,
    pub(super) offset: usize,
    pub(super) value: Value,
}

/// All measures show `#GETTING_DATA` while the code for one of them isn't loaded, whatever it
/// makes of that: they can use one another. The pivot builds again when the code is there.
pub(super) fn pivot_measure_cells(
    rows: ModelRows<'_>,
    cache: &PivotCache,
    layout: &PivotLayout,
    base: &str,
    fields: &[ModelColumn],
) -> Vec<MeasureValue> {
    if is_resident(Module::Dax) {
        let (cells, asked) =
            AwaitedModules::of(|| dax_measure_cells_family(rows, cache, layout, base, fields));
        if asked.is_empty() {
            return cells;
        }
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

/// The `_family` suffix keeps wasm-opt from inlining it, so its visitor closure, and the evaluator
/// that closure calls, stay in the DAX family.
#[inline(never)]
fn dax_measure_cells_family(
    rows: ModelRows<'_>,
    cache: &PivotCache,
    layout: &PivotLayout,
    base: &str,
    fields: &[ModelColumn],
) -> Vec<MeasureValue> {
    let model = Model::build(rows);
    let mut program = Program::new(rows.measure_sources());
    let prepared = prepare_measures(cache, &model, &mut program);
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

/// The value of the measure `id` for all rows that the filters of `cache` keep.
pub(super) fn measure_of_kept_rows(
    rows: ModelRows<'_>,
    cache: &PivotCache,
    base: &str,
    fields: &[ModelColumn],
    id: &str,
) -> Value {
    if is_resident(Module::Dax) {
        let (value, asked) =
            AwaitedModules::of(|| kept_rows_measure_family(rows, cache, base, fields, id));
        if asked.is_empty() {
            return value.unwrap_or_else(Value::Error);
        }
    }
    Value::Error(FormulaError::Loading)
}

/// Stays in the DAX family, as [`dax_measure_cells_family`] does.
#[inline(never)]
fn kept_rows_measure_family(
    rows: ModelRows<'_>,
    cache: &PivotCache,
    base: &str,
    fields: &[ModelColumn],
    id: &str,
) -> Result<Value, FormulaError> {
    let model = Model::build(rows);
    let mut program = Program::new(rows.measure_sources());
    let measure = bound_measure(id, &model, &mut program)?;
    let table = model.table_by_id(base).ok_or(FormulaError::Ref)?;
    let filter = PivotCells::new(&model, cache, table, fields)?;

    let cell = MeasureCell {
        offset: 0,
        slot: 0,
        rows: &cache.kept_rows(),
        groups: GroupPair { row: 0, column: 0 },
    };
    let mut evaluator = Evaluator::new(&model, &program, &filter);
    Ok(measure_cell(&filter, &mut evaluator, &cell, measure))
}

/// Binds each measure with every measure it reaches, or gives the error a cell of it shows.
fn prepare_measures(
    cache: &PivotCache,
    model: &Model<'_>,
    program: &mut Program,
) -> Vec<Result<u32, FormulaError>> {
    let ids = cache.values().iter().map(|value| value.measure.as_deref());
    ids.map(|id| bound_measure(id.ok_or(FormulaError::Ref)?, model, program))
        .collect()
}

fn bound_measure(id: &str, model: &Model<'_>, program: &mut Program) -> Result<u32, FormulaError> {
    let place = model
        .rows()
        .measures()
        .position(|measure| measure.id.as_str() == id);
    let index = place.map(u32_from_usize).ok_or(FormulaError::Ref)?;
    program
        .bind_measure(model, index)
        .map(|_| index)
        .map_err(crate::dax::DaxError::formula_error)
}

impl ModelRows<'_> {
    pub(crate) fn measure_sources(&self) -> Vec<MeasureSource> {
        self.measures()
            .map(|measure| MeasureSource {
                name: measure.name.as_str().into(),
                formula: measure.formula.as_str().into(),
            })
            .collect()
    }
}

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

/// DAX's infinities and NaN, which a cell cannot hold, are `#DIV/0!` and `#NUM!`.
fn shown(value: Value) -> Value {
    match value {
        Value::Number(number) if number.is_nan() => Value::Error(FormulaError::Num),
        Value::Number(number) if number.is_infinite() => Value::Error(FormulaError::DivZero),
        Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => {
            value
        }
    }
}
