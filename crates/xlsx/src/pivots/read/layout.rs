//! The layout of a pivot. A file has it on each field; what all of them say is the pivot's own.

use sheetwrite_document::{PivotFieldLayout, PivotFieldSubtotals, PivotForm, PivotSubtotals};

use crate::pivots::table::{AxisPlace, FileTable, TableField};

pub(super) struct SharedLayout {
    pub form: PivotForm,
    pub subtotals: Option<PivotSubtotals>,
    pub has_blank_lines: bool,
    repeats_labels: bool,
}

/// Where a field stands.
#[derive(Clone, Copy)]
pub(super) struct FieldPlace {
    pub is_on_rows: bool,
    /// Another field on its axis is inside it. The innermost one shows no subtotals.
    pub has_inner_fields: bool,
}

impl SharedLayout {
    pub(super) fn of(table: &FileTable) -> Self {
        let (rows, columns) = (
            fields_on(table, &table.rows),
            fields_on(table, &table.columns),
        );
        Self {
            form: rows
                .first()
                .map_or(PivotForm::Compact, |field| form_of(field)),
            subtotals: shared_subtotals(&rows, &columns),
            has_blank_lines: !rows.is_empty()
                && rows.iter().all(|field| field.has_blank_line_after_items),
            repeats_labels: table.options.repeats_labels,
        }
    }

    /// Only what differs from the pivot's own.
    pub(super) fn own_layout_of(&self, field: &TableField, place: FieldPlace) -> PivotFieldLayout {
        let shared_subtotals = match self.subtotals {
            Some(PivotSubtotals::None) => PivotFieldSubtotals::None,
            Some(PivotSubtotals::Bottom) => PivotFieldSubtotals::Bottom,
            Some(PivotSubtotals::Top) | None => PivotFieldSubtotals::Automatic,
        };
        let own_subtotals = subtotals_of(field);
        let has_shared_lines = self.has_blank_lines && place.is_on_rows;
        PivotFieldLayout {
            form: Some(form_of(field)).filter(|form| place.is_on_rows && *form != self.form),
            subtotals: (place.has_inner_fields && own_subtotals != shared_subtotals)
                .then_some(own_subtotals),
            repeats_labels: field
                .repeats_labels
                .filter(|repeats| *repeats != self.repeats_labels),
            has_blank_line_after_items: (field.has_blank_line_after_items != has_shared_lines)
                .then_some(field.has_blank_line_after_items),
            has_page_break_after_items: field.has_page_break_after_items,
        }
    }
}

fn fields_on<'t>(table: &'t FileTable, axis: &[AxisPlace]) -> Vec<&'t TableField> {
    let fields = axis.iter().filter_map(|place| match place {
        AxisPlace::Values => None,
        AxisPlace::Field(field) => table.fields.get((*field)?),
    });
    fields.collect()
}

/// `None` shows them where the form does. A pivot without outer fields shows no subtotals, but its
/// fields still say whether it would.
fn shared_subtotals(rows: &[&TableField], columns: &[&TableField]) -> Option<PivotSubtotals> {
    let mut outer: Vec<_> = [rows, columns]
        .iter()
        .filter_map(|axis| Some(axis.split_last()?.1))
        .flatten()
        .copied()
        .collect();
    let has_outer = !outer.is_empty();
    if !has_outer {
        outer.extend(rows.iter().chain(columns));
    }

    let all_have = |wanted: PivotFieldSubtotals| {
        !outer.is_empty() && outer.iter().all(|field| subtotals_of(field) == wanted)
    };
    if all_have(PivotFieldSubtotals::None) {
        Some(PivotSubtotals::None)
    } else if has_outer && all_have(PivotFieldSubtotals::Bottom) {
        Some(PivotSubtotals::Bottom)
    } else {
        None
    }
}

const fn subtotals_of(field: &TableField) -> PivotFieldSubtotals {
    match (field.has_subtotal, field.has_subtotal_on_top) {
        (false, _) => PivotFieldSubtotals::None,
        (true, false) => PivotFieldSubtotals::Bottom,
        (true, true) => PivotFieldSubtotals::Automatic,
    }
}

const fn form_of(field: &TableField) -> PivotForm {
    match (field.is_outline, field.is_compact) {
        (false, _) => PivotForm::Tabular,
        (true, true) => PivotForm::Compact,
        (true, false) => PivotForm::Outline,
    }
}
