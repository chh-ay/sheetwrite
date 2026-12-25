//! The conditional formats of a sheet, made ready for testing cells.

use std::cell::RefCell;
use std::rc::Rc;

use rustc_hash::FxHashMap;
use sheetwrite_base::{Area, CellPos};
use sheetwrite_document::{
    AverageCondition, ObjectScope, ObjectType, RangeEnd, TextCondition, TopCondition,
};

use super::conditional::RangeStats;
use super::made_rules::format_rules_family;
use super::FormulaRule;
use crate::calc::{Ast, CmpOp};
use crate::cells::{values_changed, values_revision};
use crate::formula_slots::FormulaResults;
use crate::memory::{MemoryOwnerStats, StoreMemoryStats, SHEET_INDEXES_METADATA};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::Value;

/// Excel defines its rules for texts, blanks, errors and dates as formulas, and they are
/// tested as these.
pub(super) enum Test {
    CellValue(Constants),
    Contains(TextCondition),
    Formula(FormulaRule),
    Top(TopCondition),
    Average(AverageCondition),
    /// Values that occur more than once.
    Duplicate,
    Unique,
    /// A colour scale, data bar or icon set. It holds at every number, and is drawn from the
    /// thresholds that each window resolves.
    Scale(Vec<ScalePoint>),
}

/// What the value of a cell is compared with, where no formula has to be calculated.
pub(super) enum Constants {
    One(CmpOp, Value),
    /// The bounds can come in either order.
    Between([Value; 2]),
    NotBetween([Value; 2]),
}

/// Where a point of a scale is among the numbers of the format.
pub(super) enum ScalePoint {
    End(RangeEnd),
    Value(PointValue),
    Percent(PointValue),
    Percentile(PointValue),
}

pub(super) enum PointValue {
    Number(f64),
    /// Read at the first cell.
    Formula(Ast),
}

/// One format as a window tests it. A format that reads its range reads all its areas
/// together.
pub(super) struct FormatRule {
    pub(super) areas: Vec<Area>,
    /// The cells between them, too.
    pub(super) bounds: Area,
    /// Its formulas are written for this cell.
    pub(super) first_cell: CellPos,
    pub(super) test: Test,
    pub(super) stops_others: bool,
    /// Whether its formula gives one result for a whole row, so that a window reads it once.
    pub(super) is_same_across_row: bool,
}

/// What rules read from their ranges, for the windows read at one value revision.
pub(super) type SharedStats = Rc<RangeStats>;
/// The value revision at which they were read, and those of each rule by its address.
type StatsCache = (u64, FxHashMap<usize, SharedStats>);

thread_local! {
    /// Empties at the first read after any change. A rule's address names it: a new rule
    /// takes an address only after rules change, which takes a new revision.
    static RANGE_STATS: RefCell<StatsCache> = RefCell::new((0, FxHashMap::default()));
}

/// The rules of each sheet, as the document had them at a revision of its list.
#[derive(Default)]
pub(crate) struct ConditionalRules(RefCell<FxHashMap<SheetHandle, SheetRules>>);

struct SheetRules {
    revision: u64,
    /// In the order in which they win.
    rules: Rc<[FormatRule]>,
}

impl ConditionalRules {
    /// Drops the rules of a removed sheet: its handle never renders again.
    pub(crate) fn remove_sheet(&self, sheet: SheetHandle) {
        self.0.borrow_mut().remove(&sheet);
    }

    pub(crate) fn add_memory_stats(&self, stats: &mut StoreMemoryStats) {
        let metadata = stats.owner_mut(SHEET_INDEXES_METADATA);
        let by_sheet = self.0.borrow();
        metadata.add_hash_table::<usize, SheetRules>(by_sheet.len(), by_sheet.capacity());
        for own in by_sheet.values() {
            metadata.add_vec::<FormatRule>(own.rules.len(), own.rules.len());
            for rule in &*own.rules {
                rule.add_memory(metadata);
            }
        }
    }
}

impl CellStore {
    /// `None` for a sheet without conditional formats.
    pub(super) fn rules_of(&self, sheet: SheetHandle) -> Option<Rc<[FormatRule]>> {
        let scope = ObjectScope::Sheet(self.tabs.id(sheet)?.clone());
        let objects = self.document().objects();
        let revision = objects.revision(&scope, ObjectType::ConditionalFormat);

        let mut by_sheet = self.conditional_rules.0.borrow_mut();
        let up_to_date = by_sheet
            .get(&sheet)
            .filter(|known| known.revision == revision);
        if let Some(own) = up_to_date {
            return Some(Rc::clone(&own.rules)).filter(|all| !all.is_empty());
        }

        let formats: Vec<_> = objects
            .iter(&scope, ObjectType::ConditionalFormat)
            .collect();
        // Their code came with the first of them.
        let rules = if formats.is_empty() {
            Rc::default()
        } else {
            format_rules_family(self, sheet, &formats)
        };

        // What the old ones had read is found by their addresses.
        values_changed();
        let own = SheetRules {
            revision,
            rules: Rc::clone(&rules),
        };
        by_sheet.insert(sheet, own);
        Some(rules).filter(|all| !all.is_empty())
    }
}

impl FormatRule {
    const fn add_memory(&self, metadata: &mut MemoryOwnerStats) {
        metadata.add_vec::<Area>(self.areas.len(), self.areas.capacity());
        if let Test::Scale(points) = &self.test {
            metadata.add_vec::<ScalePoint>(points.len(), points.capacity());
        }
    }

    pub(super) fn covers(&self, cell: CellPos) -> bool {
        self.areas.iter().any(|area| area.contains(cell))
    }

    /// `None` for a rule that reads only its own cell. Windows read while nothing changes,
    /// as in scrolling, share one read. A scale with a formula reads other cells too, so it
    /// reads again for each window.
    pub(super) fn range_stats(
        &self,
        store: &CellStore,
        sheet: SheetHandle,
        results: &mut FormulaResults,
    ) -> Option<SharedStats> {
        let has_formula = matches!(&self.test, Test::Scale(points)
            if points.iter().any(ScalePoint::has_formula));
        if has_formula {
            return RangeStats::read(store, sheet, self, results).map(Rc::new);
        }

        let key = std::ptr::from_ref(self) as usize;
        let revision = values_revision();
        RANGE_STATS.with_borrow_mut(|(read_at, cache)| {
            if *read_at != revision {
                *read_at = revision;
                cache.clear();
                cache.shrink_to_fit();
            }
            if let Some(stats) = cache.get(&key) {
                return Some(Rc::clone(stats));
            }

            let stats = Rc::new(RangeStats::read(store, sheet, self, results)?);
            cache.insert(key, Rc::clone(&stats));
            Some(stats)
        })
    }
}

impl ScalePoint {
    const fn has_formula(&self) -> bool {
        matches!(
            self,
            Self::Value(PointValue::Formula(_))
                | Self::Percent(PointValue::Formula(_))
                | Self::Percentile(PointValue::Formula(_))
        )
    }
}

impl Constants {
    /// `compares` gives nothing for an error, which never passes.
    pub(super) fn pass(&self, compares: impl Fn(CmpOp, &Value) -> Option<bool>) -> bool {
        let holds = |op, value: &Value| compares(op, value) == Some(true);
        let is_between = |[one, other]: &[Value; 2]| {
            (holds(CmpOp::Ge, one) && holds(CmpOp::Le, other))
                || (holds(CmpOp::Ge, other) && holds(CmpOp::Le, one))
        };

        match self {
            Self::One(op, value) => holds(*op, value),
            Self::Between(bounds) => is_between(bounds),
            Self::NotBetween(bounds) => {
                compares(CmpOp::Eq, &bounds[0]).is_some() && !is_between(bounds)
            }
        }
    }
}
