mod condition;
mod icon_set;
mod threshold;

pub use condition::{
    AverageCondition, BarAxis, BarLengths, BarPercent, CellState, ColorPoint, ColorScale, DataBar,
    DeviationCount, FormatCondition, RankCount, RelativePeriod, TextCondition, TextTest,
    TopCondition,
};
pub use icon_set::{Icon, IconBand, IconSet, IconSetName};
pub use threshold::{RangeEnd, Threshold};

use crate::address::areas::Areas;
use crate::cells::formula::FormulaChange;
use crate::document::ids::ObjectId;
use crate::edit::moved_cells::{FollowsCells, WithoutMissingSheets};
use crate::record::{record, whole_number};
use crate::sheet::tabs::Tabs;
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
        style: Box<Style> = "style",
        /// Formats with a higher number don't apply where this one does.
        stops_others: bool = "stop",
    }
}

impl FollowsCells for ConditionalFormat {
    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }

    fn rule_areas(&self) -> Option<&Areas> {
        Some(&self.areas)
    }

    fn with_formulas(&self, areas: Option<Areas>, change: &mut FormulaChange<'_>) -> Option<Self> {
        Some(Self {
            id: self.id.clone(),
            areas: areas.unwrap_or_else(|| self.areas.clone()),
            priority: self.priority,
            condition: self.condition.with_formulas(change),
            style: self.style.clone(),
            stops_others: self.stops_others,
        })
    }
}
