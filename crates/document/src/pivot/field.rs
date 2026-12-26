use std::rc::Rc;

use super::filter::{PivotDateSpan, PivotLabelFilter, PivotValueFilter};
use super::group::PivotGroup;
use super::layout::{PivotFieldLayout, PivotSort};
use super::PivotCaption;
use crate::address::column_id::ColumnId;
use crate::cells::formula::Formula;
use crate::cells::scalar_value::ScalarValue;
use crate::data_model::ModelColumn;
use crate::edit::chosen::Chosen;
use crate::record::text_length::is_within;
use crate::record::{
    checked_list, checked_text, one_of, record, whole_number, write_list, Input, Record,
};

const FIELD_COUNT_MAX: usize = 1_024;
const ITEM_COUNT_MAX: usize = 10_000;

whole_number! {
    /// Its own in the pivot. It stays when the columns of the source move.
    #[derive(PartialOrd, Ord)]
    PivotFieldId(u16), 0..=65_535
}

whole_number! {
    /// How many columns after the first one of the source.
    ColumnOffset(u16), 0..=16_383
}

/// Blank, `FALSE`, 0 and an empty text are one item, and so are texts that
/// differ only in case. Copies share the list, which can be long, because every
/// move of the source makes a new pivot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PivotItems(Rc<[ScalarValue]>);

impl PivotItems {
    pub const COUNT_MAX: usize = 10_000;

    #[must_use]
    pub fn new(items: Vec<ScalarValue>) -> Option<Self> {
        (items.len() <= Self::COUNT_MAX).then(|| Self(Rc::from(items)))
    }

    #[must_use]
    pub fn as_slice(&self) -> &[ScalarValue] {
        &self.0
    }
}

impl Record for PivotItems {
    fn read(input: &mut Input<'_, '_>) -> Self {
        Self(Rc::from(input.list(Self::COUNT_MAX)))
    }

    fn write(&self, out: &mut String) {
        write_list(out, self.0.iter());
    }
}

checked_text! {
    /// It calculates with the sums of other fields, which it names.
    PivotFormula: |formula: &str| {
        !formula.is_empty() && is_within(formula, Formula::UNITS_MAX)
    }
}

record! {
    PivotCalculation {
        name: PivotCaption = "name",
        formula: PivotFormula = "formula",
    }
}

one_of! {
    /// Where the values of a field come from.
    PivotFieldSource {
        /// Of a pivot that reads cells.
        CellsColumn(ColumnOffset) = "columnOffset",
        /// Of a pivot that reads a table.
        TableColumn(ColumnId) = "columnId",
        /// Of a pivot that reads the data model.
        ModelColumn(ModelColumn) = "modelColumn",
        /// Its column was deleted. The pivot skips the field until an undo
        /// brings the column back.
        MissingColumn(Chosen) = "missingColumn",
        Group(PivotGroup) = "group",
        Calculation(PivotCalculation) = "calculation",
    }
}

impl PivotFieldSource {
    pub(super) const fn is_calculated(&self) -> bool {
        matches!(self, Self::Calculation(_))
    }

    pub(super) const fn is_a_column(&self) -> bool {
        !matches!(self, Self::Calculation(_) | Self::Group(_))
    }
}

record! {
    /// A caption that replaces the value of an item.
    PivotItemName {
        item: ScalarValue = "item",
        name: PivotCaption = "name",
    }
}

checked_list! {
    PivotItemNames of PivotItemName, up to ITEM_COUNT_MAX
}

/// [`PivotItems`] with at least one item: an empty list could be taken for all of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OneOrMorePivotItems(PivotItems);

impl OneOrMorePivotItems {
    #[must_use]
    pub fn new(items: PivotItems) -> Option<Self> {
        (!items.as_slice().is_empty()).then_some(Self(items))
    }
}

impl Record for OneOrMorePivotItems {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let items = PivotItems::read(input);
        input.checked(Self::new(items), || {
            Self(PivotItems(Rc::from([ScalarValue::Null])))
        })
    }

    fn write(&self, out: &mut String) {
        self.0.write(out);
    }
}

one_of! {
    /// Names some items of a field. What happens to them, and what it means when nothing is
    /// chosen, stands where the choice does. It counts as a whole: a mix of two people's choices
    /// would be one that nobody made.
    PivotItemChoice {
        Only(OneOrMorePivotItems) = "only",
        /// Also the items that come later. Without any item it names all of them.
        AllBut(PivotItems) = "allBut",
    }
}

impl PivotItemChoice {
    /// Those that are listed, not those that are chosen.
    #[must_use]
    pub fn listed(&self) -> &[ScalarValue] {
        match self {
            Self::Only(items) => items.0.as_slice(),
            Self::AllBut(items) => items.as_slice(),
        }
    }
}

record! {
    /// What the pivot knows of one field, wherever it shows it.
    PivotField {
        id: PivotFieldId = "id",
        source: PivotFieldSource = "source",
        /// `None` shows the name of the column or group.
        caption: Option<PivotCaption> = "caption",
        /// Rows of the source with another item don't count. `None` is Excel's "(All)"; `AllBut` is
        /// what Excel calls "Include new items in manual filter".
        kept_items: Option<PivotItemChoice> = "keptItems",
        /// Rows of the source with another date, or none, don't count.
        kept_dates: Option<PivotDateSpan> = "keptDates",
        label_filter: Option<PivotLabelFilter> = "labelFilter",
        value_filter: Option<PivotValueFilter> = "valueFilter",
        /// `None` sorts by label, ascending.
        sort: Option<PivotSort> = "sort",
        /// The order made by hand. Items that aren't in it follow by label, and
        /// a `sort` counts before it.
        item_order: Option<PivotItems> = "itemOrder",
        item_names: Option<PivotItemNames> = "itemNames",
        /// These show one line with their totals and hide what is in them. `None` hides nothing.
        collapsed_items: Option<PivotItemChoice> = "collapsedItems",
        layout: PivotFieldLayout = "layout",
    }
}

checked_list! {
    PivotFields of PivotField, up to FIELD_COUNT_MAX
}

impl PivotFields {
    /// `None` when `change` has no new source for any field.
    pub(super) fn with_sources(
        &self,
        change: impl Fn(&PivotFieldSource) -> Option<PivotFieldSource>,
    ) -> Option<Self> {
        let changed: Vec<_> = self.0.iter().map(|field| change(&field.source)).collect();
        if changed.iter().all(Option::is_none) {
            return None;
        }

        let fields = self
            .0
            .iter()
            .zip(changed)
            .map(|(field, source)| PivotField {
                source: source.unwrap_or_else(|| field.source.clone()),
                ..field.clone()
            });

        Some(Self(fields.collect()))
    }
}
