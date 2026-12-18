//! The workbook part: which sheets the file has, its defined names and its
//! date system. Small, so it is held whole; the sheets are streamed.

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

/// One `<definedName>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefinedName {
    /// The name, such as `Rates` or `_xlnm.Print_Area`.
    pub name: String,
    /// What it refers to: a formula without its leading `=`, in the file's spelling.
    pub formula: String,
    /// The position, in tab order, of the sheet the name is local to; `None` for a workbook name.
    pub sheet: Option<u32>,
    /// Whether the name is hidden from the name manager.
    pub hidden: bool,
}

/// What the workbook part says beyond its sheets' cells.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Workbook {
    /// The sheets, in tab order.
    pub sheets: Vec<SheetInfo>,
    /// The defined names, in file order.
    pub defined_names: Vec<DefinedName>,
    /// Whether serial 0 is 1 January 1904, as files from old Mac versions of Excel have it.
    pub date_1904: bool,
}

/// A part the writer copies as it is, for what this crate does not model yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopiedPart {
    /// `xl/styles.xml`: what the cells' style indexes point into.
    Styles,
    /// The theme the styles take their colours and fonts from.
    Theme,
}
