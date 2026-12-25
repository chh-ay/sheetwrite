use super::{
    Pivot, PivotAxis, PivotField, PivotFieldFilter, PivotFieldId, PivotFieldSource,
    PivotFieldSummary, PivotShownAs, PivotSource, PivotValueId, PivotValueSource,
};
use crate::repeats::first_repeat;

/// Why a pivot can't be shown as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PivotProblem {
    FieldNotFound(PivotFieldId),
    /// A field stands on one axis, once.
    FieldPlacedTwice(PivotFieldId),
    /// Only a column can be grouped, and a calculated field only be a value.
    WrongKindOfField(PivotFieldId),
    /// The field reads another kind of source than the pivot does, or a column
    /// outside it.
    ColumnNotInSource(PivotFieldId),
    ValueNotFound(PivotValueId),
    MeasureWithoutModel,
    /// The last date is before the first one.
    DatesReversed(PivotFieldId),
}

impl Pivot {
    pub(crate) fn problem(&self) -> Option<PivotProblem> {
        self.check().err()
    }

    fn check(&self) -> Result<(), PivotProblem> {
        for field in self.fields.as_slice() {
            self.check_field(field)?;
        }

        for filter in self.filters.as_slice() {
            self.check_filter(filter)?;
        }

        self.check_axes()?;
        self.check_values()
    }

    fn find(&self, id: &PivotFieldId) -> Result<&PivotField, PivotProblem> {
        let found = self.fields.get(id);
        found.ok_or_else(|| PivotProblem::FieldNotFound(id.clone()))
    }

    fn check_groups(&self, id: &PivotFieldId) -> Result<(), PivotProblem> {
        if self.find(id)?.source.is_calculated() {
            return Err(PivotProblem::WrongKindOfField(id.clone()));
        }

        Ok(())
    }

    fn check_value(&self, id: &PivotValueId) -> Result<(), PivotProblem> {
        let mut values = self.values.as_slice().iter();
        if values.any(|value| value.id == *id) {
            return Ok(());
        }

        Err(PivotProblem::ValueNotFound(id.clone()))
    }

    fn check_field(&self, field: &PivotField) -> Result<(), PivotProblem> {
        if !self.source.has_column_of(&field.source) {
            return Err(PivotProblem::ColumnNotInSource(field.id.clone()));
        }

        if let PivotFieldSource::Group(group) = &field.source {
            if !self.find(&group.field_id)?.source.is_a_column() {
                return Err(PivotProblem::WrongKindOfField(group.field_id.clone()));
            }
        }

        let sorted_by = field.sort.as_ref().and_then(|sort| sort.by_value.as_ref());
        sorted_by.map_or(Ok(()), |by_value| self.check_value(&by_value.value_id))
    }

    fn check_filter(&self, filter: &PivotFieldFilter) -> Result<(), PivotProblem> {
        self.check_groups(&filter.field_id)?;

        let dates = filter.kept_dates.as_ref();
        if dates.is_some_and(|dates| dates.first > dates.last) {
            return Err(PivotProblem::DatesReversed(filter.field_id.clone()));
        }

        let by_value = filter.by_value.as_ref();
        by_value.map_or(Ok(()), |by_value| self.check_value(&by_value.value_id))
    }

    fn check_axes(&self) -> Result<(), PivotProblem> {
        let axes = [
            &self.axes.report_filters,
            &self.axes.rows,
            &self.axes.columns,
        ];
        let placed: Vec<_> = axes.into_iter().flat_map(PivotAxis::as_slice).collect();
        for id in &placed {
            self.check_groups(id)?;
        }

        let repeat = first_repeat(placed.len(), &|one, other| placed[one].cmp(placed[other]));
        repeat.map_or(Ok(()), |(_, again)| {
            Err(PivotProblem::FieldPlacedTwice(placed[again].clone()))
        })
    }

    fn check_values(&self) -> Result<(), PivotProblem> {
        for value in self.values.as_slice() {
            match &value.source {
                PivotValueSource::Field(summary) => self.check_summary(summary)?,
                PivotValueSource::Measure(_) => self.source.check_measure()?,
            }
        }

        Ok(())
    }

    fn check_summary(&self, summary: &PivotFieldSummary) -> Result<(), PivotProblem> {
        self.find(&summary.field_id)?;

        let shown_as = summary.shown_as.as_ref();
        let base_field_id = shown_as.and_then(PivotShownAs::base_field_id);
        base_field_id.map_or(Ok(()), |id| self.check_groups(id))
    }
}

impl PivotSource {
    const fn check_measure(&self) -> Result<(), PivotProblem> {
        match self {
            Self::Model(_) | Self::Broken(_) => Ok(()),
            Self::Cells(_) | Self::Table(_) => Err(PivotProblem::MeasureWithoutModel),
        }
    }

    fn has_column_of(&self, field: &PivotFieldSource) -> bool {
        match field {
            PivotFieldSource::CellsColumn(column) => match self {
                Self::Cells(cells) => column.is_in(cells),
                Self::Broken(_) => true,
                Self::Table(_) | Self::Model(_) => false,
            },
            PivotFieldSource::TableColumn(_) => matches!(self, Self::Table(_) | Self::Broken(_)),
            PivotFieldSource::ModelColumn(_) => matches!(self, Self::Model(_) | Self::Broken(_)),
            PivotFieldSource::MissingColumn(_)
            | PivotFieldSource::Group(_)
            | PivotFieldSource::Calculation(_) => true,
        }
    }
}
