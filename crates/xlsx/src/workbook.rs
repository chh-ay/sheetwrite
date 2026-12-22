//! The workbook part: which sheets the file has, its defined names and its
//! date system. Small, so it is held whole; the sheets are streamed.

use crate::record::Namespaces;

pub(crate) mod external;
pub(crate) mod reader;
pub(crate) mod writer;

/// Whether a sheet's tab shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Visibility {
    /// The tab shows.
    #[default]
    Visible,
    /// Hidden; the user can unhide it.
    Hidden,
    /// Hidden; only code can unhide it.
    VeryHidden,
}

/// One `<sheet>` of the workbook, in tab order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetInfo {
    /// The sheet's name.
    pub name: String,
    /// Whether its tab shows.
    pub visibility: Visibility,
}

record! {
    /// A defined name, such as `Rates` or `_xlnm.Print_Area`.
    pub struct DefinedName {
        attributes {
            /// Never `None` in a name that was read.
            name: String = "name",
            comment: String = "comment",
            custom_menu: String = "customMenu",
            description: String = "description",
            help: String = "help",
            status_bar: String = "statusBar",
            /// The place, in tab order, of the sheet the name is local to; `None` for a workbook name.
            sheet: u32 = "localSheetId",
            /// Whether the name manager leaves the name out.
            hidden: bool = "hidden",
            function: bool = "function",
            macro_procedure: bool = "vbProcedure",
            macro_sheet: bool = "xlm",
            function_group: u32 = "functionGroupId",
            shortcut_key: String = "shortcutKey",
            publish_to_server: bool = "publishToServer",
            workbook_parameter: bool = "workbookParameter",
        }
        text {
            /// What it refers to: a formula without its leading `=`, in the file's spelling.
            formula
        }
    }
}

record! {
    /// Properties of the workbook as a whole.
    pub struct WorkbookProperties {
        attributes {
            /// Whether serial 0 is 1 January 1904, as files from old Mac versions of Excel have it.
            date_1904: bool = "date1904",
            show_objects: String = "showObjects",
            show_border_unselected_tables: bool = "showBorderUnselectedTables",
            filter_privacy: bool = "filterPrivacy",
            prompted_solutions: bool = "promptedSolutions",
            show_ink_annotation: bool = "showInkAnnotation",
            backup_file: bool = "backupFile",
            save_external_link_values: bool = "saveExternalLinkValues",
            update_links: String = "updateLinks",
            code_name: String = "codeName",
            hide_pivot_field_list: bool = "hidePivotFieldList",
            show_pivot_chart_filter: bool = "showPivotChartFilter",
            allow_refresh_query: bool = "allowRefreshQuery",
            publish_items: bool = "publishItems",
            check_compatibility: bool = "checkCompatibility",
            compress_pictures: bool = "autoCompressPictures",
            refresh_connections: bool = "refreshAllConnections",
            theme_version: u32 = "defaultThemeVersion",
        }
    }
}

record! {
    /// A `<sheet>`: its name, its state and the relationship to its part.
    pub(crate) struct SheetEntry {
        attributes {
            name: String = "name",
            sheet_id: u32 = "sheetId",
            state: String = "state",
            relationship: String = "r:id",
        }
    }
}

record! {
    /// An element that only names a relationship.
    pub(crate) struct PartReference {
        attributes {
            relationship: String = "r:id",
        }
    }
}

record! {
    /// The workbook part, in the format's order.
    pub(crate) struct WorkbookFields {
        children {
            properties: Option<WorkbookProperties> = "workbookPr",
            sheets: Vec<SheetEntry> = "sheets" > "sheet",
            external_references: Vec<PartReference> = "externalReferences" > "externalReference",
            defined_names: Vec<DefinedName> = "definedNames" > "definedName",
        }
    }
}

/// What the workbook part says beyond its sheets' cells.
#[derive(Debug, Clone, Default)]
pub struct Workbook {
    /// The prefixes the file's workbook part declares.
    pub namespaces: Namespaces,
    pub properties: Option<WorkbookProperties>,
    /// The sheets, in tab order.
    pub sheets: Vec<SheetInfo>,
    /// The defined names, in file order.
    pub defined_names: Vec<DefinedName>,
}

impl Workbook {
    /// Whether the workbook counts dates from 1904.
    #[must_use]
    pub fn date_1904(&self) -> bool {
        let properties = self.properties.as_ref();
        properties.and_then(|found| found.date_1904) == Some(true)
    }
}

/// A part the writer copies as it is, for what this crate does not model yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopiedPart {
    /// `xl/styles.xml`: what the cells' style indexes point into.
    Styles,
    /// The theme the styles take their colours and fonts from.
    Theme,
}
