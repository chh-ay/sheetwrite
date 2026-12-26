use super::field::PivotItems;
use super::value::PivotValueIndex;
use super::PivotCaption;
use crate::record::text_length::is_within;
use crate::record::{checked_text, choice, record, whole_number};

checked_text! {
    /// An empty one shows nothing, which is not the same as Excel's own text.
    PivotOwnText: |text: &str| is_within(text, 255)
}

choice! {
    PivotForm {
        /// Inner fields are indented in one column.
        Compact = "compact",
        Outline = "outline",
        Tabular = "tabular",
    }
}

choice! {
    PivotSubtotals {
        None = "none",
        /// In the row of the item itself. The tabular form can't show them there.
        Top = "top",
        Bottom = "bottom",
    }
}

choice! {
    PivotFieldSubtotals {
        /// Where the form shows them, also when the pivot has none.
        Automatic = "automatic",
        None = "none",
        Top = "top",
        Bottom = "bottom",
    }
}

record! {
    /// Where a setting is `None`, the one of the pivot counts.
    PivotFieldLayout {
        form: Option<PivotForm> = "form",
        subtotals: Option<PivotFieldSubtotals> = "subtotals",
        repeats_labels: Option<bool> = "repeatsLabels",
        has_blank_line_after_items: Option<bool> = "blankLineAfterItems",
        /// Only on paper.
        has_page_break_after_items: bool = "pageBreakAfterItems",
    }
}

record! {
    PivotValueSort {
        value_index: PivotValueIndex = "valueIndex",
        /// The item of the other axis whose values count, outermost first.
        /// `None` is the grand total.
        other_axis_item: Option<PivotItems> = "otherAxisItem",
    }
}

record! {
    PivotSort {
        is_descending: bool = "descending",
        /// `None` sorts by label.
        by_value: Option<PivotValueSort> = "byValue",
    }
}

record! {
    PivotStyle {
        /// `None` is Excel's None: no colours at all.
        name: Option<PivotCaption> = "name",
        hides_row_headers: bool = "plainRowHeaders",
        hides_column_headers: bool = "plainColumnHeaders",
        has_banded_rows: bool = "bandedRows",
        has_banded_columns: bool = "bandedColumns",
    }
}

whole_number! {
    /// In characters for each level.
    PivotIndent(u8), 0..=127
}

whole_number! {
    /// Among the fields of its axis, 0 is outermost.
    PivotAxisPosition(u16), 0..=256
}

record! {
    /// How the pivot is laid out. What Excel has switched on is named by what
    /// switching it off does.
    PivotLayout {
        /// `None` is compact.
        form: Option<PivotForm> = "form",
        /// `None` shows them where the form does.
        subtotals: Option<PivotSubtotals> = "subtotals",
        repeats_labels: bool = "repeatsLabels",
        has_blank_line_after_items: bool = "blankLineAfterItems",
        /// `None` is 1.
        indent: Option<PivotIndent> = "indent",
        /// Each value has its own row in place of its own column.
        has_values_on_rows: bool = "valuesOnRows",
        /// `None` is innermost.
        values_position: Option<PivotAxisPosition> = "valuesPosition",
        hides_grand_total_row: bool = "hidesGrandTotalRow",
        hides_grand_total_column: bool = "hidesGrandTotalColumn",
        hides_field_headers: bool = "hidesFieldHeaders",
        hides_expand_buttons: bool = "hidesExpandButtons",
        row_header: Option<PivotOwnText> = "rowHeader",
        column_header: Option<PivotOwnText> = "columnHeader",
        /// In place of a value that has no data.
        empty_text: Option<PivotOwnText> = "emptyText",
        /// In place of an error.
        error_text: Option<PivotOwnText> = "errorText",
        /// Otherwise a refresh fits them to their content.
        keeps_column_widths: bool = "keepsColumnWidths",
        /// Otherwise a refresh keeps the formats that cells were given.
        resets_formats: bool = "resetsFormats",
        /// Otherwise a double click on a value lists the rows behind it.
        hides_details: bool = "hidesDetails",
    }
}
