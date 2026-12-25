use std::rc::Rc;

use sheetwrite_base::Col;

use super::group::PivotGroup;
use super::layout::{PivotFieldLayout, PivotSort};
use super::PivotCaption;
use crate::chosen::Chosen;
use crate::column_id::{is_a_name, ColumnId};
use crate::data_model::ModelColumn;
use crate::formula::Formula;
use crate::ids::SheetId;
use crate::record::{by_id, checked_list, checked_text, one_of, record, write_list, Input, Record};
use crate::scalar_value::ScalarValue;
use crate::sheet_area::SheetArea;
use crate::text_rules::is_within;

pub(super) const FIELD_COUNT_MAX: usize = 1_024;
const ITEM_COUNT_MAX: usize = 10_000;

checked_text! {
    /// Its own in the pivot. It stays when the columns of the source move. Two people who
    /// each add a field give them different ids.
    PivotFieldId: is_a_name
}

record! {
    /// It names the column itself, so it reads the same one when somebody else gives the
    /// pivot another source at the same moment.
    PivotSheetColumn {
        sheet_id: SheetId = "sheetId",
        column: Col = "column",
    }
}

impl PivotSheetColumn {
    pub(super) fn is_in(&self, cells: &SheetArea) -> bool {
        let (first, last) = (cells.area.first(), cells.area.last());
        self.sheet_id == cells.sheet_id
            && (first.col.index()..=last.col.index()).contains(&self.column.index())
    }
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
        CellsColumn(PivotSheetColumn) = "sheetColumn",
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

one_of! {
    /// Items that show one line with their totals and hide what is in them.
    PivotCollapsedItems {
        Only(PivotItems) = "only",
        AllBut(PivotItems) = "allBut",
    }
}

record! {
    /// What the pivot knows of one field, wherever it shows it. Its filters are in
    /// [`super::PivotFilters`].
    PivotField {
        id: PivotFieldId = "id",
        source: PivotFieldSource = "source",
        /// `None` shows the name of the column or group.
        caption: Option<PivotCaption> = "caption",
        /// `None` sorts by label, ascending.
        sort: Option<PivotSort> = "sort",
        /// The order made by hand. Items that aren't in it follow by label, and
        /// a `sort` counts before it.
        item_order: Option<PivotItems> = "itemOrder",
        item_names: Option<PivotItemNames> = "itemNames",
        collapsed_items: Option<PivotCollapsedItems> = "collapsedItems",
        layout: PivotFieldLayout = "layout",
    }
}

by_id! {
    PivotFields of PivotField, by id: PivotFieldId, up to FIELD_COUNT_MAX,
    changed by PivotFieldChange in PivotFieldsPatch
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
