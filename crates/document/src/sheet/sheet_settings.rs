use sheetwrite_base::place::Axis;
use sheetwrite_base::shift::Cut;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::Shift;

use crate::record::record;
use crate::sheet::frozen_panes::FrozenPanes;
use crate::sheet::page_setup::PageSetup;
use crate::sheet::sheet_protection::SheetProtection;
use crate::sheet::sheet_view::SheetView;
use crate::style::line_runs::LineRuns;
use crate::style::line_settings::ColumnPatch;
use crate::style::line_settings::ColumnSettings;
use crate::style::line_settings::HeightInPoints;
use crate::style::line_settings::RowPatch;
use crate::style::line_settings::RowSettings;
use crate::style::line_settings::WidthInDigits;
use crate::table::sheet_filter::SheetFilter;

record! {
    /// What a sheet has once, besides its cells, its tab and its objects.
    #[derive(Default)]
    SheetSettings {
        rows: LineRuns<RowSettings> = "rows",
        columns: LineRuns<ColumnSettings> = "columns",
        line_defaults: LineDefaults = "lineDefaults",
        view: SheetView = "view",
        frozen: FrozenPanes = "frozen",
        filter: Option<SheetFilter> = "filter",
        page_setup: PageSetup = "pageSetup",
        protection: Option<SheetProtection> = "protection",
    }
}

record! {
    /// For the rows and columns without settings of their own.
    #[derive(Default)]
    LineDefaults {
        height: Option<HeightInPoints> = "height",
        width: Option<WidthInDigits> = "width",
        hides_rows: bool = "hidesRows",
        /// Else the row that sums up a group is below it.
        sums_up_above: bool = "sumsUpAbove",
        /// Else the column that sums up a group is right of it.
        sums_up_at_the_left: bool = "sumsUpAtTheLeft",
    }
}

/// One setting is one change, so that two people can change different ones at
/// once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsChange {
    Rows(LineRuns<RowPatch>),
    Columns(LineRuns<ColumnPatch>),
    LineDefaults(LineDefaults),
    View(SheetView),
    Frozen(FrozenPanes),
    Filter(Option<SheetFilter>),
    PageSetup(Box<PageSetup>),
    Protection(Option<Box<SheetProtection>>),
}

/// The settings of whole rows and columns that are cut.
pub(crate) struct CutSettings {
    rows: Option<LineRuns<RowSettings>>,
    columns: Option<LineRuns<ColumnSettings>>,
}

impl SheetSettings {
    /// Returns the change that undoes this one; `None` when nothing is
    /// different.
    pub(crate) fn change(&mut self, change: SettingsChange) -> Option<SettingsChange> {
        match change {
            SettingsChange::Rows(patches) => {
                let undo = self.rows.change(&patches);
                (!undo.is_empty()).then_some(SettingsChange::Rows(undo))
            }
            SettingsChange::Columns(patches) => {
                let undo = self.columns.change(&patches);
                (!undo.is_empty()).then_some(SettingsChange::Columns(undo))
            }
            SettingsChange::LineDefaults(defaults) => {
                replace_if_new(&mut self.line_defaults, defaults).map(SettingsChange::LineDefaults)
            }
            SettingsChange::View(view) => {
                replace_if_new(&mut self.view, view).map(SettingsChange::View)
            }
            SettingsChange::Frozen(frozen) => {
                replace_if_new(&mut self.frozen, frozen).map(SettingsChange::Frozen)
            }
            SettingsChange::Filter(filter) => {
                replace_if_new(&mut self.filter, filter).map(SettingsChange::Filter)
            }
            SettingsChange::PageSetup(setup) => replace_if_new(&mut self.page_setup, *setup)
                .map(|before| SettingsChange::PageSetup(Box::new(before))),
            SettingsChange::Protection(protection) => {
                replace_if_new(&mut self.protection, protection.map(|boxed| *boxed))
                    .map(|before| SettingsChange::Protection(before.map(Box::new)))
            }
        }
    }

    /// The changes that make these settings from the default ones.
    pub(crate) fn into_changes(self) -> impl Iterator<Item = SettingsChange> {
        let plain = Self::default();
        let differs = |is_different: bool, change: SettingsChange| is_different.then_some(change);
        [
            differs(
                !self.rows.is_empty(),
                SettingsChange::Rows(self.rows.to_patches()),
            ),
            differs(
                !self.columns.is_empty(),
                SettingsChange::Columns(self.columns.to_patches()),
            ),
            differs(
                self.line_defaults != plain.line_defaults,
                SettingsChange::LineDefaults(self.line_defaults),
            ),
            differs(self.view != plain.view, SettingsChange::View(self.view)),
            differs(
                self.frozen != plain.frozen,
                SettingsChange::Frozen(self.frozen),
            ),
            differs(self.filter.is_some(), SettingsChange::Filter(self.filter)),
            differs(
                self.page_setup != plain.page_setup,
                SettingsChange::PageSetup(Box::new(self.page_setup)),
            ),
            differs(
                self.protection.is_some(),
                SettingsChange::Protection(self.protection.map(Box::new)),
            ),
        ]
        .into_iter()
        .flatten()
    }

    /// The settings follow their cells. Returns what an undo has to change after
    /// it has moved the cells back.
    pub(crate) fn shift(&mut self, shift: Shift) -> Vec<SettingsChange> {
        let mut undo = Vec::new();
        let back = shift.reversed();
        match shift {
            Shift::Lines(lines) => self.shift_lines(lines, &mut undo),
            Shift::Cut(cut) => {
                let cut_settings = self.cut(cut);
                undo.extend(self.paste(cut, cut_settings));
            }
            Shift::Part(_) => {}
        }

        let filter = self
            .filter
            .as_ref()
            .and_then(|filter| filter.after_shift(shift));
        let filter_back = filter.as_ref().and_then(|after| after.after_shift(back));
        let filter_before = std::mem::replace(&mut self.filter, filter);
        if filter_back != filter_before {
            undo.push(SettingsChange::Filter(filter_before));
        }

        let page_setup = self.page_setup.after_shift(shift);
        let page_setup_back = page_setup.after_shift(back);
        let page_setup_before = std::mem::replace(&mut self.page_setup, page_setup);
        if page_setup_back != page_setup_before {
            undo.push(SettingsChange::PageSetup(Box::new(page_setup_before)));
        }

        undo
    }

    fn shift_lines(&mut self, shift: LineShift, undo: &mut Vec<SettingsChange>) {
        match shift.axis() {
            Axis::Row => {
                let lost = self.rows.shift(shift);
                undo.extend((!lost.is_empty()).then_some(SettingsChange::Rows(lost)));
            }
            Axis::Column => {
                let lost = self.columns.shift(shift);
                undo.extend((!lost.is_empty()).then_some(SettingsChange::Columns(lost)));
            }
        }

        let frozen = self.frozen.after_shift(shift);
        let frozen_before = std::mem::replace(&mut self.frozen, frozen);
        if frozen.after_shift(shift.reversed()) != frozen_before {
            undo.push(SettingsChange::Frozen(frozen_before));
        }
    }
}

impl SheetSettings {
    /// Only whole rows and columns take their settings along, as in Excel.
    pub(crate) fn cut(&mut self, cut: Cut) -> CutSettings {
        let (rows, columns) = (
            cut.source().lines(Axis::Row),
            cut.source().lines(Axis::Column),
        );
        CutSettings {
            rows: columns.is_whole_sheet().then(|| self.rows.cut(rows)),
            columns: rows.is_whole_sheet().then(|| self.columns.cut(columns)),
        }
    }

    /// Returns what an undo has to change after it has cut the cells back.
    pub(crate) fn paste(&mut self, cut: Cut, settings: CutSettings) -> Vec<SettingsChange> {
        let lines = |axis| (cut.source().lines(axis), cut.target().lines(axis));
        let mut undo = Vec::new();
        if let Some(rows) = settings.rows {
            let (from, landing) = lines(Axis::Row);
            let lost = self.rows.paste(rows, from, landing);
            undo.extend((!lost.is_empty()).then_some(SettingsChange::Rows(lost)));
        }

        if let Some(columns) = settings.columns {
            let (from, landing) = lines(Axis::Column);
            let lost = self.columns.paste(columns, from, landing);
            undo.extend((!lost.is_empty()).then_some(SettingsChange::Columns(lost)));
        }

        undo
    }
}

/// Returns the value from before, or `None` when nothing changes.
fn replace_if_new<T: PartialEq>(value: &mut T, new_value: T) -> Option<T> {
    (*value != new_value).then(|| std::mem::replace(value, new_value))
}
