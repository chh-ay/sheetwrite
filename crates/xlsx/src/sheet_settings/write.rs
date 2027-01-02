use sheetwrite_base::{Area, CellPos, Col, Row};
use sheetwrite_document::{
    Color, ColumnSettings, FrozenPanes, GroupDepth, LineDefaults, LineRuns, SheetSettings,
    SheetView, WidthInDigits, ZoomPercent,
};

use super::filter::write_filter_and_sort;
use super::print::{fits_pages, write_print_settings};
use super::protection::write_sheet_protection;
use crate::columns::USUAL_WIDTH;
use crate::formats::{write_color, NewFormats};
use crate::xml::writer::{Element, OpenTag};

/// Of Calibri with 11 points. A file has to name one.
const USUAL_HEIGHT: f64 = 15.0;

/// `Some(true)`, which writes the attribute, or `None`, which leaves it to Excel's default.
pub(super) fn if_on(is_on: bool) -> Option<bool> {
    is_on.then_some(true)
}

/// `Some(false)`, for what is on unless a file turns it off.
pub(super) fn if_off(is_off: bool) -> Option<bool> {
    is_off.then_some(false)
}

/// `<sheetPr>`, the first element of a sheet.
pub(crate) fn write_properties(
    sheet: &mut Element<'_>,
    settings: &SheetSettings,
    tab_color: Option<Color>,
) {
    let LineDefaults {
        sums_up_above,
        sums_up_at_the_left,
        ..
    } = settings.line_defaults;
    let fits = fits_pages(&settings.page_setup);
    let has_outline = sums_up_above || sums_up_at_the_left;
    if tab_color.is_none() && !has_outline && !fits {
        return;
    }

    let mut properties = sheet.child("sheetPr").content();
    if let Some(color) = tab_color {
        write_color(properties.child("tabColor"), color);
    }
    if has_outline {
        properties
            .child("outlinePr")
            .optional_attribute("summaryBelow", if_off(sums_up_above))
            .optional_attribute("summaryRight", if_off(sums_up_at_the_left));
    }
    if fits {
        properties.child("pageSetUpPr").attribute("fitToPage", true);
    }
}

/// From `<sheetViews>` to `<cols>`.
pub(crate) fn write_before_rows(
    sheet: &mut Element<'_>,
    settings: &SheetSettings,
    formats: &mut NewFormats,
) {
    write_view(sheet, &settings.view, settings.frozen);
    write_line_defaults(sheet, settings);
    write_columns(
        sheet,
        &settings.columns,
        settings.line_defaults.width,
        formats,
    );
}

/// From `<sheetProtection>` to `<sortState>`, right after the rows.
pub(crate) fn write_after_rows(
    sheet: &mut Element<'_>,
    settings: &SheetSettings,
    formats: &mut NewFormats,
) {
    if let Some(protection) = &settings.protection {
        write_sheet_protection(sheet, protection);
    }
    write_filter_and_sort(sheet, settings, formats);
}

/// From `<printOptions>` to `<colBreaks>`.
pub(crate) fn write_print(sheet: &mut Element<'_>, settings: &SheetSettings) {
    write_print_settings(sheet, &settings.page_setup);
}

fn write_view(sheet: &mut Element<'_>, view: &SheetView, frozen: FrozenPanes) {
    if *view == SheetView::default() && frozen == FrozenPanes::default() {
        return;
    }

    let SheetView {
        layout,
        zoom,
        is_right_to_left,
        hides_grid_lines,
        grid_line_color,
        hides_headings,
        hides_zeros,
        hides_outline_buttons,
        shows_formulas,
    } = view;
    let mut views = sheet.child("sheetViews").content();
    let mut shown = views
        .child("sheetView")
        .optional_attribute("showFormulas", if_on(*shows_formulas))
        .optional_attribute("showGridLines", if_off(*hides_grid_lines))
        .optional_attribute("showRowColHeaders", if_off(*hides_headings))
        .optional_attribute("showZeros", if_off(*hides_zeros))
        .optional_attribute("rightToLeft", if_on(*is_right_to_left))
        .optional_attribute("showOutlineSymbols", if_off(*hides_outline_buttons))
        .optional_attribute("defaultGridColor", if_off(grid_line_color.is_some()))
        .optional_attribute("view", *layout)
        .optional_attribute("colorId", grid_line_color.map(|color| color.get()))
        .optional_attribute("zoomScale", zoom.map(ZoomPercent::get))
        .attribute("workbookViewId", 0_u32)
        .content();
    write_frozen_panes(&mut shown, frozen);
}

fn write_frozen_panes(view: &mut Element<'_>, frozen: FrozenPanes) {
    let rows = frozen.rows.map(|count| count.get());
    let columns = frozen.columns.map(|count| count.get());
    let active = match (rows, columns) {
        (None, None) => return,
        (Some(_), None) => "bottomLeft",
        (None, Some(_)) => "topRight",
        (Some(_), Some(_)) => "bottomRight",
    };

    let first_moving = Row::new(rows.unwrap_or(0))
        .zip(Col::new(columns.unwrap_or(0)))
        .map(|(row, column)| CellPos { row, col: column });
    view.child("pane")
        .optional_attribute("xSplit", columns)
        .optional_attribute("ySplit", rows)
        .optional_attribute("topLeftCell", first_moving.map(|at| Area::new(at, at)))
        .attribute("activePane", active)
        .attribute("state", "frozen");
}

/// Excel makes room beside the headings for as many groups as this element says.
fn write_line_defaults(sheet: &mut Element<'_>, settings: &SheetSettings) {
    let LineDefaults {
        height,
        width,
        hides_rows,
        // In `<sheetPr>`.
        sums_up_above: _,
        sums_up_at_the_left: _,
    } = settings.line_defaults;
    let deepest = |depths: &mut dyn Iterator<Item = Option<GroupDepth>>| {
        depths.flatten().map(GroupDepth::get).max()
    };
    let row_depth = deepest(&mut settings.rows.iter().map(|(_, its)| its.group_depth));
    let column_depth = deepest(&mut settings.columns.iter().map(|(_, its)| its.group_depth));

    let says_nothing = height.is_none() && width.is_none() && !hides_rows;
    if says_nothing && row_depth.is_none() && column_depth.is_none() {
        return;
    }

    sheet
        .child("sheetFormatPr")
        .optional_attribute("defaultColWidth", width.map(WidthInDigits::get))
        .attribute(
            "defaultRowHeight",
            height.map_or(USUAL_HEIGHT, |own| own.get()),
        )
        .optional_attribute("customHeight", if_on(height.is_some()))
        .optional_attribute("zeroHeight", if_on(hides_rows))
        .optional_attribute("outlineLevelRow", row_depth)
        .optional_attribute("outlineLevelCol", column_depth);
}

fn write_columns(
    sheet: &mut Element<'_>,
    columns: &LineRuns<ColumnSettings>,
    usual_width: Option<WidthInDigits>,
    formats: &mut NewFormats,
) {
    if columns.is_empty() {
        return;
    }

    let mut list = sheet.child("cols").content();
    for (lines, its) in columns.iter() {
        let ColumnSettings {
            width,
            width_fits_numbers,
            is_hidden,
            group_depth,
            has_collapsed_group,
            format,
            // No file can say it.
            number_locale: _,
        } = its;
        let shown_width = width
            .or(usual_width)
            .map_or(USUAL_WIDTH, WidthInDigits::get);
        let style = format.as_deref().map(|own| formats.place_of(own.clone()));
        write_column(
            list.child("col")
                .attribute("min", lines.first() + 1)
                .attribute("max", lines.last() + 1)
                .attribute("width", shown_width)
                .optional_attribute("style", style),
            [
                ("hidden", *is_hidden),
                ("bestFit", *width_fits_numbers),
                ("customWidth", width.is_some()),
                ("collapsed", *has_collapsed_group),
            ],
            *group_depth,
        );
    }
}

fn write_column(mut column: OpenTag<'_>, marks: [(&str, bool); 4], depth: Option<GroupDepth>) {
    for (name, is_on) in marks {
        column = column.optional_attribute(name, if_on(is_on));
    }
    column.optional_attribute("outlineLevel", depth.map(GroupDepth::get));
}
