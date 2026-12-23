//! What `xl/metadata.xml` says about cells: which formulas spill, and why cells show the newer errors
//! `#SPILL!` and `#CALC!`. The reasons are rich values, in parts of their own.

use rustc_hash::FxHashMap;
use sheetwrite_base::CellError;

use super::{MAIN_NAMESPACE, OFFICE_RELATIONSHIPS};
use crate::sheet::{ErrorReason, SpillObstacle, WrittenCell, WrittenValue};
use crate::xml::XML_DECLARATION;

const RICH_DATA: &str = "http://schemas.microsoft.com/office/spreadsheetml/2017/richdata";
const RICH_DATA_RELATIONSHIPS: &str = "http://schemas.microsoft.com/office/2017/06/relationships";

const SPILL_TYPE: &str = concat!(
    "<metadataType name=\"XLDAPR\" minSupportedVersion=\"120000\" copy=\"1\" pasteAll=\"1\" ",
    "pasteValues=\"1\" merge=\"1\" splitFirst=\"1\" rowColShift=\"1\" clearFormats=\"1\" ",
    "clearComments=\"1\" assign=\"1\" coerce=\"1\" cellMeta=\"1\"/>",
);
const SPILL_ENTRY: &str = concat!(
    "<futureMetadata name=\"XLDAPR\" count=\"1\"><bk><extLst>",
    "<ext uri=\"{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}\">",
    "<xda:dynamicArrayProperties fDynamic=\"1\" fCollapsed=\"0\"/></ext></extLst></bk></futureMetadata>",
);
const RICH_VALUE_TYPE: &str = concat!(
    "<metadataType name=\"XLRICHVALUE\" minSupportedVersion=\"120000\" copy=\"1\" pasteAll=\"1\" ",
    "pasteValues=\"1\" merge=\"1\" splitFirst=\"1\" rowColShift=\"1\" clearFormats=\"1\" ",
    "clearComments=\"1\" assign=\"1\" coerce=\"1\"/>",
);

/// Excel writes the same in every workbook.
const RICH_VALUE_TYPES: &str = concat!(
    "<rvTypesInfo xmlns=\"http://schemas.microsoft.com/office/spreadsheetml/2017/richdata2\" ",
    "xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" mc:Ignorable=\"x\" ",
    "xmlns:x=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><global><keyFlags>",
    "<key name=\"_Self\"><flag name=\"ExcludeFromFile\" value=\"1\"/>",
    "<flag name=\"ExcludeFromCalcComparison\" value=\"1\"/></key>",
    "<key name=\"_DisplayString\"><flag name=\"ExcludeFromCalcComparison\" value=\"1\"/></key>",
    "<key name=\"_Flags\"><flag name=\"ExcludeFromCalcComparison\" value=\"1\"/></key>",
    "<key name=\"_Format\"><flag name=\"ExcludeFromCalcComparison\" value=\"1\"/></key>",
    "<key name=\"_SubLabel\"><flag name=\"ExcludeFromCalcComparison\" value=\"1\"/></key>",
    "<key name=\"_Attribution\"><flag name=\"ExcludeFromCalcComparison\" value=\"1\"/></key>",
    "<key name=\"_Icon\"><flag name=\"ExcludeFromCalcComparison\" value=\"1\"/></key>",
    "<key name=\"_Display\"><flag name=\"ExcludeFromCalcComparison\" value=\"1\"/></key>",
    "<key name=\"_CanonicalPropertyNames\"><flag name=\"ExcludeFromCalcComparison\" value=\"1\"/></key>",
    "<key name=\"_ClassificationId\"><flag name=\"ExcludeFromCalcComparison\" value=\"1\"/></key>",
    "</keyFlags></global></rvTypesInfo>",
);

/// Which numbers a rich value has, in the order that Excel writes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Structure {
    WithReason,
    FromAnotherCell,
    WithSize,
}

impl Structure {
    const ALL: [Self; 3] = [Self::WithReason, Self::FromAnotherCell, Self::WithSize];

    /// In [`Self::ALL`].
    const fn place(self) -> u32 {
        match self {
            Self::WithReason => 0,
            Self::FromAnotherCell => 1,
            Self::WithSize => 2,
        }
    }

    const fn keys(self) -> &'static str {
        match self {
            Self::WithReason => "<k n=\"errorType\" t=\"i\"/><k n=\"subType\" t=\"i\"/>",
            Self::FromAnotherCell => "<k n=\"errorType\" t=\"i\"/><k n=\"propagated\" t=\"b\"/>",
            Self::WithSize => concat!(
                "<k n=\"colOffset\" t=\"i\"/><k n=\"errorType\" t=\"i\"/>",
                "<k n=\"rwOffset\" t=\"i\"/><k n=\"subType\" t=\"i\"/>",
            ),
        }
    }
}

/// A part of the workbook, with its type and relationship in full.
pub(super) struct MetadataPart {
    pub(super) name: &'static str,
    pub(super) content_type: &'static str,
    pub(super) relationship: String,
    pub(super) xml: String,
}

#[derive(Debug, Default)]
pub(super) struct WrittenMetadata {
    pub(super) has_spills: bool,
    /// The place of each rich value, by its XML.
    places: FxHashMap<String, usize>,
    /// The same in their order.
    values: Vec<String>,
}

impl WrittenMetadata {
    /// The cell's `vm` for one with a newer error. `is_result` is true for a cell that shows the
    /// result of a formula, its own or another's.
    pub(super) fn value_mark(&mut self, cell: &WrittenCell<'_>, is_result: bool) -> Option<usize> {
        let WrittenValue::Error(error) = cell.value else {
            return None;
        };
        let error_type = type_of_error(error)?;

        let (structure, numbers) = match cell.error_reason {
            Some(ErrorReason::Calculation(reason)) => {
                (Structure::WithReason, vec![error_type, reason])
            }
            Some(ErrorReason::BlockedSpill { by, rows, columns }) => {
                // Excel gives no size for one that goes past the edge.
                let [below, beside] = match by {
                    SpillObstacle::SheetEdge => [0, 0],
                    SpillObstacle::Cells | SpillObstacle::Table | SpillObstacle::MergedCells => {
                        [rows.saturating_sub(1), columns.saturating_sub(1)]
                    }
                };
                let reason = number_of_obstacle(by);
                (Structure::WithSize, vec![beside, error_type, below, reason])
            }
            None if is_result => (Structure::FromAnotherCell, vec![error_type, 1]),
            None => (Structure::WithReason, vec![error_type, 0]),
        };

        let mut xml = format!("<rv s=\"{}\">", structure.place());
        for number in numbers {
            xml.push_str(&format!("<v>{number}</v>"));
        }
        xml.push_str("</rv>");

        let place = *self.places.entry(xml).or_insert_with_key(|new_value| {
            self.values.push(new_value.clone());
            self.values.len()
        });
        Some(place)
    }

    pub(super) fn parts(&self) -> Vec<MetadataPart> {
        let mut parts = Vec::new();
        if self.has_spills || !self.values.is_empty() {
            parts.push(MetadataPart {
                name: "xl/metadata.xml",
                content_type:
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml",
                relationship: format!("{OFFICE_RELATIONSHIPS}/sheetMetadata"),
                xml: self.metadata_xml(),
            });
        }
        if self.values.is_empty() {
            return parts;
        }

        let count = self.values.len();
        let values = self.values.concat();
        let structures: String = Structure::ALL
            .iter()
            .map(|structure| format!("<s t=\"_error\">{}</s>", structure.keys()))
            .collect();
        let structure_count = Structure::ALL.len();
        parts.extend([
            MetadataPart {
                name: "xl/richData/rdrichvalue.xml",
                content_type: "application/vnd.ms-excel.rdrichvalue+xml",
                relationship: format!("{RICH_DATA_RELATIONSHIPS}/rdRichValue"),
                xml: format!(
                    "{XML_DECLARATION}<rvData xmlns=\"{RICH_DATA}\" count=\"{count}\">{values}</rvData>"
                ),
            },
            MetadataPart {
                name: "xl/richData/rdrichvaluestructure.xml",
                content_type: "application/vnd.ms-excel.rdrichvaluestructure+xml",
                relationship: format!("{RICH_DATA_RELATIONSHIPS}/rdRichValueStructure"),
                xml: format!(
                    "{XML_DECLARATION}<rvStructures xmlns=\"{RICH_DATA}\" count=\"{structure_count}\">{structures}</rvStructures>"
                ),
            },
            MetadataPart {
                name: "xl/richData/rdRichValueTypes.xml",
                content_type: "application/vnd.ms-excel.rdrichvaluetypes+xml",
                relationship: format!("{RICH_DATA_RELATIONSHIPS}/rdRichValueTypes"),
                xml: format!("{XML_DECLARATION}{RICH_VALUE_TYPES}"),
            },
        ]);
        parts
    }

    fn metadata_xml(&self) -> String {
        let (spill_type, spill_entry, spill_cells) = if self.has_spills {
            let cells = "<cellMetadata count=\"1\"><bk><rc t=\"1\" v=\"0\"/></bk></cellMetadata>";
            (SPILL_TYPE, SPILL_ENTRY, cells)
        } else {
            ("", "", "")
        };
        let count = self.values.len();
        let rich_type = if count > 0 { RICH_VALUE_TYPE } else { "" };
        let type_count = usize::from(self.has_spills) + usize::from(count > 0);

        let mut xml = format!(
            "{XML_DECLARATION}<metadata xmlns=\"{MAIN_NAMESPACE}\" xmlns:xlrd=\"{RICH_DATA}\" \
             xmlns:xda=\"http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray\">\
             <metadataTypes count=\"{type_count}\">{spill_type}{rich_type}</metadataTypes>{spill_entry}"
        );
        if count > 0 {
            xml.push_str(&format!(
                "<futureMetadata name=\"XLRICHVALUE\" count=\"{count}\">"
            ));
            for index in 0..count {
                xml.push_str(&format!(
                    "<bk><extLst><ext uri=\"{{3e2802c4-a4d2-4d8b-9148-e3be6c30e623}}\">\
                     <xlrd:rvb i=\"{index}\"/></ext></extLst></bk>"
                ));
            }
            xml.push_str("</futureMetadata>");
        }
        xml.push_str(spill_cells);
        if count > 0 {
            xml.push_str(&format!("<valueMetadata count=\"{count}\">"));
            for index in 0..count {
                xml.push_str(&format!("<bk><rc t=\"{type_count}\" v=\"{index}\"/></bk>"));
            }
            xml.push_str("</valueMetadata>");
        }
        xml.push_str("</metadata>");
        xml
    }
}

/// Excel's number of the error, for those that it writes as rich values.
const fn type_of_error(error: CellError) -> Option<u32> {
    match error {
        CellError::Spill => Some(8),
        CellError::Calc => Some(13),
        CellError::DivZero
        | CellError::Ref
        | CellError::Num
        | CellError::Value
        | CellError::Name
        | CellError::Na
        | CellError::Loading
        | CellError::Null
        | CellError::GettingData
        | CellError::Circular
        | CellError::Busy => None,
    }
}

const fn number_of_obstacle(obstacle: SpillObstacle) -> u32 {
    match obstacle {
        SpillObstacle::Cells => 1,
        SpillObstacle::SheetEdge => 3,
        SpillObstacle::Table => 5,
        SpillObstacle::MergedCells => 6,
    }
}
