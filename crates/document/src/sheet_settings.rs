use sheetwrite_base::{Axis, Cut, LineShift, Lines, Shift};

use crate::frozen_panes::FrozenPanes;
use crate::line_runs::LineRuns;
use crate::line_settings::{
    ColumnPatch, ColumnSettings, HeightInPoints, RowPatch, RowSettings, WidthInDigits,
};
use crate::page_setup::PageSetup;
use crate::record::{record, Fields, Input, ObjectWriter, Record};
use crate::sheet_filter::SheetFilter;
use crate::sheet_protection::SheetProtection;
use crate::sheet_view::SheetView;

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

impl SettingsChange {
    /// The lines whose cells look or read otherwise after the change.
    pub(crate) fn restyled_lines(&self) -> Vec<Lines> {
        match self {
            Self::Columns(patches) => patches
                .iter()
                .filter(|(_, patch)| patch.format.is_some() || patch.number_locale.is_some())
                .map(|(lines, _)| lines)
                .collect(),
            Self::Rows(_)
            | Self::LineDefaults(_)
            | Self::View(_)
            | Self::Frozen(_)
            | Self::Filter(_)
            | Self::PageSetup(_)
            | Self::Protection(_) => Vec::new(),
        }
    }

    /// The change for the same rows and columns after somebody else's edit of lines
    /// on its sheet; `None` when they are gone. The second value says whether a part
    /// of it is gone with its lines.
    pub(crate) fn after_lines(&self, shift: LineShift) -> (Option<Self>, bool) {
        match self {
            Self::Rows(patches) => {
                let (after, has_lost) = patches.after_shift(shift);
                ((!after.is_empty()).then_some(Self::Rows(after)), has_lost)
            }
            Self::Columns(patches) => {
                let (after, has_lost) = patches.after_shift(shift);
                let left = (!after.is_empty()).then_some(Self::Columns(after));
                (left, has_lost)
            }
            Self::Frozen(frozen) => (Some(Self::Frozen(frozen.after_shift(shift))), false),
            Self::Filter(Some(filter)) => {
                let after = filter.after_shift(Shift::Lines(shift));
                let is_gone = after.is_none();
                (after.map(|left| Self::Filter(Some(left))), is_gone)
            }
            Self::PageSetup(setup) => {
                let after = setup.after_shift(Shift::Lines(shift));
                (Some(Self::PageSetup(Box::new(after))), false)
            }
            Self::Filter(None) | Self::LineDefaults(_) | Self::View(_) | Self::Protection(_) => {
                (Some(self.clone()), false)
            }
        }
    }

    pub(crate) const fn is_about_cells(&self) -> bool {
        match self {
            Self::Rows(_)
            | Self::Columns(_)
            | Self::LineDefaults(_)
            | Self::Frozen(_)
            | Self::Filter(_) => true,
            Self::View(_) | Self::PageSetup(_) | Self::Protection(_) => false,
        }
    }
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

    /// Whether the change would change nothing.
    pub(crate) fn has(&self, change: &SettingsChange) -> bool {
        match change {
            SettingsChange::Rows(patches) => self.rows.has(patches),
            SettingsChange::Columns(patches) => self.columns.has(patches),
            SettingsChange::LineDefaults(defaults) => self.line_defaults == *defaults,
            SettingsChange::View(view) => self.view == *view,
            SettingsChange::Frozen(frozen) => self.frozen == *frozen,
            SettingsChange::Filter(filter) => self.filter == *filter,
            SettingsChange::PageSetup(setup) => self.page_setup == **setup,
            SettingsChange::Protection(protection) => {
                self.protection.as_ref() == protection.as_deref()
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
        let landing = cut.target();
        let mut undo = Vec::new();
        if let Some(rows) = settings.rows {
            let lost = self.rows.paste(&rows, landing.lines(Axis::Row));
            undo.extend((!lost.is_empty()).then_some(SettingsChange::Rows(lost)));
        }

        if let Some(columns) = settings.columns {
            let lost = self.columns.paste(&columns, landing.lines(Axis::Column));
            undo.extend((!lost.is_empty()).then_some(SettingsChange::Columns(lost)));
        }

        undo
    }
}

/// Returns the value from before, or `None` when nothing changes.
fn replace_if_new<T: PartialEq>(value: &mut T, new_value: T) -> Option<T> {
    (*value != new_value).then(|| std::mem::replace(value, new_value))
}

const CHANGE_NAMES: [&str; 8] = [
    "rows",
    "columns",
    "lineDefaults",
    "view",
    "frozen",
    "filter",
    "pageSetup",
    "protection",
];

/// An object with the one setting that changes, such as `{"frozen":{"rowCount":2}}`.
/// `null` takes a filter or a protection away.
impl Record for SettingsChange {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &CHANGE_NAMES);
        let mut given = CHANGE_NAMES.into_iter().filter(|name| fields.has(name));
        let (name, second) = (given.next(), given.next());
        if let Some(too_much) = second {
            fields.refuse(too_much);
        }

        match name {
            Some("columns") => Self::Columns(fields.field("columns")),
            Some("lineDefaults") => Self::LineDefaults(fields.field("lineDefaults")),
            Some("view") => Self::View(fields.field("view")),
            Some("frozen") => Self::Frozen(fields.field("frozen")),
            Some("filter") => Self::Filter(fields.field("filter")),
            Some("pageSetup") => Self::PageSetup(Box::new(fields.field("pageSetup"))),
            Some("protection") => {
                let protection: Option<SheetProtection> = fields.field("protection");
                Self::Protection(protection.map(Box::new))
            }
            Some(_) => Self::Rows(fields.field("rows")),
            None => {
                fields.refuse("rows");
                Self::Rows(LineRuns::default())
            }
        }
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        match self {
            Self::Rows(patches) => object.field_always("rows", patches),
            Self::Columns(patches) => object.field_always("columns", patches),
            Self::LineDefaults(defaults) => object.field_always("lineDefaults", defaults),
            Self::View(view) => object.field_always("view", view),
            Self::Frozen(frozen) => object.field_always("frozen", frozen),
            Self::Filter(filter) => object.field_always("filter", filter),
            Self::PageSetup(setup) => object.field_always("pageSetup", &**setup),
            Self::Protection(protection) => match protection {
                Some(own) => object.field_always("protection", &**own),
                None => object.field_always("protection", &None::<SheetProtection>),
            },
        }
        object.close();
    }
}

#[cfg(test)]
mod tests;
