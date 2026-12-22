//! What a worksheet says besides its rows and cells. The rows are streamed
//! (`sheet`); this is small and held whole, in two records because the
//! format puts some of it before the rows and the rest after them.

use crate::error::Result;
use crate::io::Input;
use crate::record::{Children, Fields, Namespaces};
use crate::styles::Color;
use crate::xml::reader::XmlReader;

record! {
    /// Where the summary rows and columns of outline groups are.
    pub struct OutlineProperties {
        attributes {
            apply_styles: bool = "applyStyles",
            /// Whether a group's summary row is below it; it is when left out.
            summary_below: bool = "summaryBelow",
            /// Whether a group's summary column is right of it; it is when left out.
            summary_right: bool = "summaryRight",
            show_symbols: bool = "showOutlineSymbols",
        }
    }
}

record! {
    /// How the sheet's page setup scales it.
    pub struct PageSetupProperties {
        attributes {
            auto_page_breaks: bool = "autoPageBreaks",
            fit_to_page: bool = "fitToPage",
        }
    }
}

record! {
    /// Properties of the sheet as a whole.
    pub struct SheetProperties {
        attributes {
            sync_horizontal: bool = "syncHorizontal",
            sync_vertical: bool = "syncVertical",
            sync_ref: String = "syncRef",
            transition_evaluation: bool = "transitionEvaluation",
            transition_entry: bool = "transitionEntry",
            published: bool = "published",
            code_name: String = "codeName",
            /// Whether a filter hides rows of the sheet.
            filter_mode: bool = "filterMode",
            format_conditions_calculation: bool = "enableFormatConditionsCalculation",
        }
        children {
            tab_color: Option<Color> = "tabColor",
            outline: Option<OutlineProperties> = "outlinePr",
            page_setup: Option<PageSetupProperties> = "pageSetUpPr",
        }
    }
}

record! {
    /// The sizes of the rows and columns that give none of their own.
    pub struct SheetFormat {
        attributes {
            /// In characters of the default font, without padding.
            base_column_width: u32 = "baseColWidth",
            /// In characters of the default font.
            default_column_width: f64 = "defaultColWidth",
            /// In points.
            default_row_height: f64 = "defaultRowHeight",
            custom_height: bool = "customHeight",
            /// Whether rows without attributes are hidden.
            zero_height: bool = "zeroHeight",
            thick_top: bool = "thickTop",
            thick_bottom: bool = "thickBottom",
            outline_level_row: u32 = "outlineLevelRow",
            outline_level_column: u32 = "outlineLevelCol",
        }
    }
}

record! {
    /// The columns from `first` to `last`, counted from 1.
    pub struct Columns {
        attributes {
            first: u32 = "min",
            last: u32 = "max",
            /// In characters of the default font.
            width: f64 = "width",
            /// The place of the columns' format in the stylesheet's cell formats.
            style: u32 = "style",
            hidden: bool = "hidden",
            best_fit: bool = "bestFit",
            custom_width: bool = "customWidth",
            phonetic: bool = "phonetic",
            outline_level: u32 = "outlineLevel",
            collapsed: bool = "collapsed",
        }
    }
}

record! {
    /// What a worksheet says between its `<dimension>` and its rows.
    pub struct SheetHead {
        children {
            format: Option<SheetFormat> = "sheetFormatPr",
            columns: Vec<Columns> = "cols" > "col",
        }
    }
}

/// A worksheet without its rows and cells.
#[derive(Debug, Clone, Default)]
pub struct Worksheet {
    /// The prefixes the file's worksheet declares.
    pub namespaces: Namespaces,
    pub properties: Option<SheetProperties>,
    pub head: SheetHead,
}

impl Worksheet {
    /// Reads the child `name` of the worksheet, whose start tag `xml` just
    /// gave, to its end; `false`, having read nothing, for one not kept.
    pub(crate) fn read_child<I: Input>(
        &mut self,
        name: &str,
        xml: &mut XmlReader<I>,
    ) -> Result<bool> {
        if name == "sheetPr" {
            self.properties.read_child(None, xml)?;
            return Ok(true);
        }
        self.head.child(name, xml)
    }
}
