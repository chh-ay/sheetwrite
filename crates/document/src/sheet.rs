//! Tabs, views, protection, frozen panes and the page setup.

pub(crate) mod frozen_panes;
pub(crate) mod named_view;
pub(crate) mod page_setup;
pub(crate) mod protected_range;
pub(crate) mod sheet_name;
pub(crate) mod sheet_protection;
pub(crate) mod sheet_settings;
pub(crate) mod sheet_view;
pub(crate) mod tabs;

pub use frozen_panes::{FrozenColumnCount, FrozenPanes, FrozenRowCount};
pub use named_view::{
    NamedView, SheetCondition, SheetConditions, SheetViewFilter, TableCondition, TableConditions,
    TableViewFilter, ViewFilter, ViewFilters,
};
pub use page_setup::{
    HeaderAndFooter, Inches, PageBreaks, PageCount, PageCounts, PageMargins, PageNumber,
    PageOrientation, PageSetup, PageText, PageTexts, PaperNumber, PrintPercent, PrintSize,
    PrintedErrors, PrintedNotes, TitleColumns, TitleRows,
};
pub use protected_range::ProtectedRange;
pub use sheet_name::{SheetName, SheetNameFault};
pub use sheet_protection::{
    AlgorithmName, Base64Text, LegacyHash, PasswordCheck, PasswordHash, RoundCount, SheetAction,
    SheetProtection, WorkbookProtection,
};
pub use sheet_settings::{LineDefaults, SettingsChange, SheetSettings};
pub use sheet_view::{SheetView, ViewLayout, ZoomPercent};
pub use tabs::{SheetVisibility, Tab, TabChange, TabRefusal, Tabs};
