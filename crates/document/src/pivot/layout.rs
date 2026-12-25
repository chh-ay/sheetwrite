use super::field::PivotItems;
use super::value::PivotValueId;
use super::PivotCaption;
use crate::record::{checked_text, choice, record, whole_number};
use crate::text_rules::is_within;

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
        value_id: PivotValueId = "valueId",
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
