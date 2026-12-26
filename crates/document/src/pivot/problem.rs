use super::{
    Pivot, PivotField, PivotFieldId, PivotFieldSource, PivotFieldSummary, PivotShownAs,
    PivotSource, PivotValueIndex, PivotValueSource,
};
use crate::address::sheet_area::SheetArea;
use crate::record::sorted_positions::sorted_positions;

/// Why a pivot can't be shown as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PivotProblem {
    FieldIdTaken(PivotFieldId),
    FieldNotFound(PivotFieldId),
    /// A field groups the rows or the columns, once.
    FieldPlacedTwice(PivotFieldId),
    /// Only a column can be grouped, and a calculated field only be a value.
    WrongKindOfField(PivotFieldId),
    /// The field reads another kind of source than the pivot does, or a column
    /// past its end.
    ColumnNotInSource(PivotFieldId),
    ValueNotFound(PivotValueIndex),
    MeasureWithoutModel,
    /// The last date is before the first one.
    DatesReversed(PivotFieldId),
}

/// The fields, and their positions in the order of the ids.
struct FieldsById<'p> {
    fields: &'p [PivotField],
    positions: Vec<usize>,
}

impl<'p> FieldsById<'p> {
    fn new(fields: &'p [PivotField]) -> Self {
        let by_id = |one: usize, other: usize| fields[one].id.cmp(&fields[other].id);

        Self {
            fields,
            positions: sorted_positions(fields.len(), &by_id),
        }
    }

    /// The position of the field in the pivot.
    fn position(&self, id: PivotFieldId) -> Result<usize, PivotProblem> {
        let found = self
            .positions
            .binary_search_by(|&position| self.fields[position].id.cmp(&id));
        let Ok(index) = found else {
            return Err(PivotProblem::FieldNotFound(id));
        };

        Ok(self.positions[index])
    }

    fn find(&self, id: PivotFieldId) -> Result<&'p PivotField, PivotProblem> {
        Ok(&self.fields[self.position(id)?])
    }

    fn check_groups(&self, id: PivotFieldId) -> Result<(), PivotProblem> {
        if self.find(id)?.source.is_calculated() {
            return Err(PivotProblem::WrongKindOfField(id));
        }

        Ok(())
    }

    fn repeated_id(&self) -> Option<PivotFieldId> {
        let ids = self
            .positions
            .iter()
            .map(|&position| self.fields[position].id);
        let mut pairs = ids.clone().zip(ids.skip(1));
        pairs.find(|(one, next)| one == next).map(|(id, _)| id)
    }
}

impl Pivot {
    pub(crate) fn problem(&self) -> Option<PivotProblem> {
        self.check().err()
    }

    fn check(&self) -> Result<(), PivotProblem> {
        let by_id = FieldsById::new(self.fields.as_slice());
        if let Some(id) = by_id.repeated_id() {
            return Err(PivotProblem::FieldIdTaken(id));
        }

        for field in self.fields.as_slice() {
            self.check_field(field, &by_id)?;
        }

        self.check_axes(&by_id)?;
        self.check_values(&by_id)
    }

    fn check_field(&self, field: &PivotField, by_id: &FieldsById<'_>) -> Result<(), PivotProblem> {
        if !self.source.has_column_of(&field.source) {
            return Err(PivotProblem::ColumnNotInSource(field.id));
        }

        if let PivotFieldSource::Group(group) = &field.source {
            let grouped = by_id.find(group.field_id)?;
            if !grouped.source.is_a_column() {
                return Err(PivotProblem::WrongKindOfField(group.field_id));
            }
        }

        if field
            .kept_dates
            .as_ref()
            .is_some_and(|dates| dates.first > dates.last)
        {
            return Err(PivotProblem::DatesReversed(field.id));
        }

        let filtered_by = field.value_filter.as_ref().map(|filter| filter.value_index);
        let sorted_by = field.sort.as_ref().and_then(|sort| sort.by_value.as_ref());
        let named_values = [filtered_by, sorted_by.map(|by_value| by_value.value_index)];
        let value_count = self.values.as_slice().len();
        let missing = named_values
            .into_iter()
            .flatten()
            .find(|index| usize::from(index.get()) >= value_count);

        missing.map_or(Ok(()), |index| Err(PivotProblem::ValueNotFound(index)))
    }

    fn check_axes(&self, by_id: &FieldsById<'_>) -> Result<(), PivotProblem> {
        let mut is_placed = vec![false; by_id.fields.len()];
        for &field_id in self.rows.as_slice().iter().chain(self.columns.as_slice()) {
            by_id.check_groups(field_id)?;

            let position = by_id.position(field_id)?;
            if is_placed[position] {
                return Err(PivotProblem::FieldPlacedTwice(field_id));
            }

            is_placed[position] = true;
        }

        Ok(())
    }

    fn check_values(&self, by_id: &FieldsById<'_>) -> Result<(), PivotProblem> {
        for value in self.values.as_slice() {
            match &value.source {
                PivotValueSource::Field(summary) => check_summary(by_id, summary)?,
                PivotValueSource::Measure(_) => self.source.check_measure()?,
            }
        }

        Ok(())
    }
}

fn check_summary(by_id: &FieldsById<'_>, summary: &PivotFieldSummary) -> Result<(), PivotProblem> {
    by_id.find(summary.field_id)?;

    let base_field_id = summary
        .shown_as
        .as_ref()
        .and_then(PivotShownAs::base_field_id);
    base_field_id.map_or(Ok(()), |id| by_id.check_groups(id))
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
            PivotFieldSource::CellsColumn(offset) => match self {
                Self::Cells(SheetArea { area, .. }) => {
                    let width = area.last().col.index() - area.first().col.index() + 1;
                    u32::from(offset.get()) < width
                }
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
