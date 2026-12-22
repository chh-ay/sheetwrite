mod condition;
mod icon_set;
mod threshold;

pub use condition::AverageCondition;
pub use condition::BarAxis;
pub use condition::BarLengths;
pub use condition::BarPercent;
pub use condition::CellState;
pub use condition::ColorPoint;
pub use condition::ColorScale;
pub use condition::DataBar;
pub use condition::DatePeriod;
pub use condition::DeviationCount;
pub use condition::FormatCondition;
pub use condition::RankCount;
pub use condition::TextCondition;
pub use condition::TextTest;
pub use condition::TopCondition;
pub use icon_set::Icon;
pub use icon_set::IconBand;
pub use icon_set::IconSet;
pub use icon_set::IconSetName;
pub use threshold::RangeEnd;
pub use threshold::Threshold;

use crate::areas::Areas;
use crate::formula::{Formula, FormulaReferences};
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{FollowsCells, HoldsFormulas, MoveRefusal, MovedCells, Pieces};
use crate::record::{record, whole_number};
use crate::style::Style;

whole_number!(
    /// Formats with a lower number win. Those with the same number are the parts
    /// of one format, or go by their ids.
    FormatPriority(i32),
    1..=2_147_483_647
);

record! {
    /// Changes how cells look by what they hold. Its formulas are written for the
    /// first cell of its first area.
    ConditionalFormat {
        id: ObjectId = "id",
        areas: Areas = "areas",
        priority: FormatPriority = "priority",
        condition: FormatCondition = "condition",
        /// Empty for colour scales, data bars and icon sets, which draw
        /// themselves.
        style: Style = "style",
        /// Formats with a higher number don't apply where this one does.
        stops_others: bool = "stop",
    }
}

impl FollowsCells for ConditionalFormat {
    fn pieces_after_move(
        &self,
        scope: &ObjectScope,
        moved: &MovedCells<'_>,
        formulas: &dyn FormulaReferences,
    ) -> Result<Option<Pieces<Self>>, MoveRefusal> {
        moved.follow_formulas(scope, self, formulas)
    }

    fn with_formulas(&self, change: &mut dyn FnMut(&Formula) -> Formula) -> Option<Self> {
        Some(self.with(Some(self.areas.clone()), change))
    }

    fn rule_areas(&self) -> Option<&Areas> {
        Some(&self.areas)
    }

    fn rule_written_for(&self, areas: Areas, formulas: &dyn FormulaReferences) -> Option<Self> {
        self.written_for(areas, formulas)
    }
}

impl HoldsFormulas for ConditionalFormat {
    fn areas(&self) -> Option<&Areas> {
        Some(&self.areas)
    }

    fn with(&self, areas: Option<Areas>, change: &mut dyn FnMut(&Formula) -> Formula) -> Self {
        Self {
            id: self.id.clone(),
            areas: areas.unwrap_or_else(|| self.areas.clone()),
            priority: self.priority,
            condition: self.condition.with_formulas(change),
            style: self.style.clone(),
            stops_others: self.stops_others,
        }
    }
}
