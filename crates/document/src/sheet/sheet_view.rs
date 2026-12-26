use crate::record::{choice, record, whole_number};
use crate::style::PaletteIndex;

record! {
    /// How a sheet looks to everybody who opens it. The active cell and the
    /// scroll position are each person's own and aren't here.
    #[derive(Default)]
    SheetView {
        layout: Option<ViewLayout> = "layout",
        zoom: Option<ZoomPercent> = "zoomPercent",
        is_right_to_left: bool = "isRightToLeft",
        hides_grid_lines: bool = "hidesGridLines",
        grid_line_color: Option<PaletteIndex> = "gridLineColor",
        hides_headings: bool = "hidesHeadings",
        hides_zeros: bool = "hidesZeros",
        hides_outline_buttons: bool = "hidesOutlineButtons",
        shows_formulas: bool = "showsFormulas",
    }
}

choice! {
    ViewLayout {
        PageBreaks = "pageBreaks",
        Pages = "pages",
    }
}

whole_number! {
    ZoomPercent(u16), 10..=400
}
