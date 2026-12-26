//! The values of a pivot, and how each is shown.

use rustc_hash::FxHashSet;
use sheetwrite_base::name_key;
use sheetwrite_document::{
    Chosen, ComparedPivotItem, FormatCode, ListOrder, PivotAggregation, PivotBaseItem,
    PivotCaption, PivotComparison, PivotFieldId, PivotFieldSummary, PivotShownAs, PivotValue,
    PivotValueId, PivotValueSource, PivotValues,
};

use super::fields::FilePivotFields;
use super::Read;
use crate::pivots::table::DataField;
use crate::pivots::{PivotObstacle, ShownAsType, SUMMARIES};

/// What the file writes in place of an item for Excel's "(previous)" and "(next)".
const PREVIOUS_ITEM: usize = 1_048_828;
const NEXT_ITEM: usize = 1_048_829;

pub(super) fn read_values(
    fields: &FilePivotFields<'_>,
    number_format: impl Fn(u32) -> Option<FormatCode>,
) -> Read<PivotValues> {
    let mut names = FxHashSet::default();
    let mut values = Vec::new();
    for (order, value) in (0_u32..).zip(&fields.table.values) {
        let place = value.field.ok_or(PivotObstacle::MissingField)?;
        let known = fields.fields.get(place);
        let field = known.ok_or(PivotObstacle::MissingField)?;
        let aggregation = summary_of(value)?;

        // Excel names every value. One with Excel's own name follows its summary when that changes.
        let mut usual = format!("{} of {}", aggregation.caption(), field.name);
        if names.contains(&name_key(&usual)) {
            usual = format!("{usual}{}", order + 1);
        }
        // Excel saves `name=""` for a value whose name it got empty.
        let given = value.caption.as_deref().filter(|name| !name.is_empty());
        let name = given.unwrap_or(&usual);
        names.insert(name_key(name));

        let shown_as = shown_as(fields, value)?;
        let is_share = shown_as.as_ref().is_some_and(PivotShownAs::is_share);
        let format = value.number_format.and_then(&number_format);
        values.push(PivotValue {
            id: PivotValueId::new(name).ok_or(PivotObstacle::MissingField)?,
            order: ListOrder::nth(order),
            source: PivotValueSource::Field(PivotFieldSummary {
                field_id: field.in_values.clone(),
                aggregation,
                shown_as,
            }),
            caption: PivotCaption::new(name).filter(|_| name != usual),
            // A share has this one by itself.
            number_format: format.filter(|code| !is_share || code.as_str() != "0.00%"),
        });
    }
    PivotValues::new(values).ok_or(PivotObstacle::TooLarge)
}

/// Whether a value sums up the field, or compares with it.
pub(super) fn reads_field(values: &PivotValues, id: &PivotFieldId) -> bool {
    values.as_slice().iter().any(|value| match &value.source {
        PivotValueSource::Field(summary) => {
            let base = summary
                .shown_as
                .as_ref()
                .and_then(PivotShownAs::base_field_id);
            summary.field_id == *id || base == Some(id)
        }
        PivotValueSource::Measure(_) => false,
    })
}

fn summary_of(value: &DataField) -> Read<PivotAggregation> {
    let word = value.summary.as_deref().unwrap_or("sum");
    let known = SUMMARIES.iter().find(|(_, own)| *own == word);
    known
        .map(|(aggregation, _)| *aggregation)
        .ok_or(PivotObstacle::UnknownSummary)
}

fn shown_as(fields: &FilePivotFields<'_>, value: &DataField) -> Read<Option<PivotShownAs>> {
    let unknown = PivotObstacle::UnknownShownAs;
    let base_field = || Ok(fields.on_axis(Some(value.base_field))?.id.clone());
    let base_item = || {
        let item = match value.base_item {
            PREVIOUS_ITEM => PivotComparison::Previous(Chosen),
            NEXT_ITEM => PivotComparison::Next(Chosen),
            place => {
                let field = fields.on_axis(Some(value.base_field))?;
                let found = field.item_at(place).cloned();
                PivotComparison::Item(ComparedPivotItem {
                    value: found.ok_or(unknown)?,
                })
            }
        };
        Ok(PivotBaseItem {
            field_id: base_field()?,
            item,
        })
    };

    Ok(Some(match value.shown_as.ok_or(unknown)? {
        ShownAsType::Normal => return Ok(None),
        ShownAsType::PercentOfTotal => PivotShownAs::PercentOfGrandTotal(Chosen),
        ShownAsType::PercentOfColumn => PivotShownAs::PercentOfColumnTotal(Chosen),
        ShownAsType::PercentOfRow => PivotShownAs::PercentOfRowTotal(Chosen),
        ShownAsType::PercentOfParentRow => PivotShownAs::PercentOfParentRowTotal(Chosen),
        ShownAsType::PercentOfParentColumn => PivotShownAs::PercentOfParentColumnTotal(Chosen),
        ShownAsType::Index => PivotShownAs::Index(Chosen),
        ShownAsType::PercentOfParent => PivotShownAs::PercentOfParentTotal(base_field()?),
        ShownAsType::RunningTotal => PivotShownAs::RunningTotal(base_field()?),
        ShownAsType::PercentOfRunningTotal => PivotShownAs::PercentRunningTotal(base_field()?),
        ShownAsType::RankAscending => PivotShownAs::RankFromSmallest(base_field()?),
        ShownAsType::RankDescending => PivotShownAs::RankFromLargest(base_field()?),
        ShownAsType::Percent => PivotShownAs::PercentOf(base_item()?),
        ShownAsType::Difference => PivotShownAs::DifferenceFrom(base_item()?),
        ShownAsType::PercentDifference => PivotShownAs::PercentDifferenceFrom(base_item()?),
    }))
}
