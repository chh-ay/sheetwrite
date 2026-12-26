use super::field::PivotFieldId;
use super::PivotCaption;
use crate::chosen::Chosen;
use crate::column_id::is_a_name;
use crate::ids::ObjectId;
use crate::record::{by_id, checked_text, choice, one_of, record, ListOrder};
use crate::scalar_value::ScalarValue;
use crate::style::FormatCode;

const VALUE_COUNT_MAX: usize = 256;

checked_text! {
    /// Its own in the pivot. It stays when values are added, moved or removed.
    PivotValueId: is_a_name
}

choice! {
    PivotAggregation {
        Sum = "sum",
        /// Excel's Count: every value that isn't blank.
        Count = "count",
        /// Excel's Count Numbers.
        CountNumbers = "countNumbers",
        CountDistinct = "countDistinct",
        Average = "average",
        Min = "min",
        Max = "max",
        Product = "product",
        StandardDeviation = "standardDeviation",
        /// Of the whole population, not of a sample.
        PopulationStandardDeviation = "populationStandardDeviation",
        Variance = "variance",
        PopulationVariance = "populationVariance",
    }
}

impl PivotAggregation {
    /// How the caption of a value starts that has none of its own: "Sum" in "Sum of Sales".
    #[must_use]
    pub const fn caption(self) -> &'static str {
        match self {
            Self::Sum => "Sum",
            Self::Count | Self::CountNumbers => "Count",
            Self::CountDistinct => "Distinct Count",
            Self::Average => "Average",
            Self::Min => "Min",
            Self::Max => "Max",
            Self::Product => "Product",
            Self::StandardDeviation => "StdDev",
            Self::PopulationStandardDeviation => "StdDevp",
            Self::Variance => "Var",
            Self::PopulationVariance => "Varp",
        }
    }
}

record! {
    ComparedPivotItem {
        value: ScalarValue = "value",
    }
}

one_of! {
    PivotComparison {
        Item(ComparedPivotItem) = "item",
        Previous(Chosen) = "previous",
        Next(Chosen) = "next",
    }
}

record! {
    PivotBaseItem {
        field_id: PivotFieldId = "fieldId",
        item: PivotComparison = "comparedWith",
    }
}

one_of! {
    /// Excel's Show Values As.
    PivotShownAs {
        PercentOfGrandTotal(Chosen) = "percentOfGrandTotal",
        PercentOfColumnTotal(Chosen) = "percentOfColumnTotal",
        PercentOfRowTotal(Chosen) = "percentOfRowTotal",
        PercentOfParentRowTotal(Chosen) = "percentOfParentRowTotal",
        PercentOfParentColumnTotal(Chosen) = "percentOfParentColumnTotal",
        Index(Chosen) = "index",
        PercentOfParentTotal(PivotFieldId) = "percentOfParentTotal",
        RunningTotal(PivotFieldId) = "runningTotal",
        PercentRunningTotal(PivotFieldId) = "percentRunningTotal",
        RankFromSmallest(PivotFieldId) = "rankFromSmallest",
        RankFromLargest(PivotFieldId) = "rankFromLargest",
        PercentOf(PivotBaseItem) = "percentOf",
        DifferenceFrom(PivotBaseItem) = "differenceFrom",
        PercentDifferenceFrom(PivotBaseItem) = "percentDifferenceFrom",
    }
}

impl PivotShownAs {
    /// Whether it shows a part of something else, as a percentage.
    #[must_use]
    pub const fn is_share(&self) -> bool {
        match self {
            Self::PercentOfGrandTotal(_)
            | Self::PercentOfColumnTotal(_)
            | Self::PercentOfRowTotal(_)
            | Self::PercentOfParentRowTotal(_)
            | Self::PercentOfParentColumnTotal(_)
            | Self::PercentOfParentTotal(_)
            | Self::PercentRunningTotal(_)
            | Self::PercentOf(_)
            | Self::PercentDifferenceFrom(_) => true,
            Self::Index(_)
            | Self::RunningTotal(_)
            | Self::RankFromSmallest(_)
            | Self::RankFromLargest(_)
            | Self::DifferenceFrom(_) => false,
        }
    }

    /// The field that it compares with or runs along.
    #[must_use]
    pub const fn base_field_id(&self) -> Option<&PivotFieldId> {
        match self {
            Self::PercentOfGrandTotal(_)
            | Self::PercentOfColumnTotal(_)
            | Self::PercentOfRowTotal(_)
            | Self::PercentOfParentRowTotal(_)
            | Self::PercentOfParentColumnTotal(_)
            | Self::Index(_) => None,
            Self::PercentOfParentTotal(field_id)
            | Self::RunningTotal(field_id)
            | Self::PercentRunningTotal(field_id)
            | Self::RankFromSmallest(field_id)
            | Self::RankFromLargest(field_id) => Some(field_id),
            Self::PercentOf(base)
            | Self::DifferenceFrom(base)
            | Self::PercentDifferenceFrom(base) => Some(&base.field_id),
        }
    }
}

record! {
    PivotFieldSummary {
        field_id: PivotFieldId = "fieldId",
        /// A calculated field is always summed.
        aggregation: PivotAggregation = "aggregation",
        shown_as: Option<PivotShownAs> = "shownAs",
    }
}

one_of! {
    PivotValueSource {
        Field(PivotFieldSummary) = "field",
        /// Only in a pivot that reads the data model.
        Measure(ObjectId) = "measureId",
    }
}

record! {
    PivotValue {
        id: PivotValueId = "id",
        order: ListOrder = "order",
        source: PivotValueSource = "source",
        /// `None` is Excel's own, such as "Sum of Net".
        caption: Option<PivotCaption> = "caption",
        number_format: Option<FormatCode> = "numberFormat",
    }
}

by_id! {
    PivotValues of PivotValue, by id: PivotValueId, in order, up to VALUE_COUNT_MAX,
    changed by PivotValueChange in PivotValuesPatch
}
