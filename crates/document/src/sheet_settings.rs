use sheetwrite_base::{Axis, Cut, LineShift, Shift};

use crate::column_names::{ColumnNamePatch, ColumnNames};
use crate::frozen_panes::FrozenPanes;
use crate::line_runs::{LineRuns, SummaryPlace};
use crate::line_settings::{
    ColumnPatch, ColumnSettings, HeightInPoints, RowPatch, RowSettings, WidthInDigits,
};
use crate::page_setup::PageSetup;
use crate::record::{record, Fields, Input, ObjectWriter, Record};
use crate::sheet_filter::SheetFilter;
use crate::sheet_protection::SheetProtection;
use crate::sheet_sort::SheetSort;
use crate::sheet_view::SheetView;

record! {
    /// What a sheet has once, besides its cells, its tab and its objects.
    #[derive(Default)]
    SheetSettings {
        rows: LineRuns<RowSettings> = "rows",
        columns: LineRuns<ColumnSettings> = "columns",
        column_names: ColumnNames = "columnNames",
        line_defaults: LineDefaults = "lineDefaults",
        view: SheetView = "view",
        frozen: FrozenPanes = "frozen",
        filter: Option<SheetFilter> = "filter",
        sort: Option<SheetSort> = "sort",
        page_setup: PageSetup = "pageSetup",
        protection: Option<SheetProtection> = "protection",
    }
}

impl SheetSettings {
    /// A sheet can have hundreds of thousands of runs of rows, and everything else is short.
    #[must_use]
    pub fn without_rows(&self) -> Self {
        let Self {
            rows: _,
            columns,
            column_names,
            line_defaults,
            view,
            frozen,
            filter,
            sort,
            page_setup,
            protection,
        } = self;
        Self {
            rows: LineRuns::default(),
            columns: columns.clone(),
            column_names: column_names.clone(),
            line_defaults: line_defaults.clone(),
            view: view.clone(),
            frozen: *frozen,
            filter: filter.clone(),
            sort: sort.clone(),
            page_setup: page_setup.clone(),
            protection: protection.clone(),
        }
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
    ColumnNames(ColumnNamePatch),
    LineDefaults(LineDefaults),
    View(SheetView),
    Frozen(FrozenPanes),
    Filter(Option<SheetFilter>),
    Sort(Option<SheetSort>),
    PageSetup(Box<PageSetup>),
    Protection(Option<Box<SheetProtection>>),
}

impl SettingsChange {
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
            Self::ColumnNames(patch) => {
                let (after, has_lost) = patch.after_shift(Shift::Lines(shift));
                (Some(Self::ColumnNames(after)), has_lost)
            }
            Self::Frozen(frozen) => (Some(Self::Frozen(frozen.after_shift(shift))), false),
            Self::Filter(Some(filter)) => {
                let after = filter.after_shift(Shift::Lines(shift));
                let is_gone = after.is_none();
                (after.map(|left| Self::Filter(Some(left))), is_gone)
            }
            Self::Sort(Some(sort)) => {
                let after = sort.after_shift(Shift::Lines(shift));
                let is_gone = after.is_none();
                (after.map(|left| Self::Sort(Some(left))), is_gone)
            }
            Self::PageSetup(setup) => {
                let after = setup.after_shift(Shift::Lines(shift));
                (Some(Self::PageSetup(Box::new(after))), false)
            }
            Self::Filter(None)
            | Self::Sort(None)
            | Self::LineDefaults(_)
            | Self::View(_)
            | Self::Protection(_) => (Some(self.clone()), false),
        }
    }

    /// What is left of this change once somebody else has made `theirs` on the same sheet:
    /// what they set stays theirs.
    pub(crate) fn without_fields_of(&self, theirs: &Self) -> Option<Self> {
        if std::mem::discriminant(self) != std::mem::discriminant(theirs) {
            return Some(self.clone());
        }

        match (self, theirs) {
            (Self::Rows(own), Self::Rows(others)) => {
                let rows = own.without_fields_of(others);
                (!rows.is_empty()).then_some(Self::Rows(rows))
            }
            (Self::Columns(own), Self::Columns(others)) => {
                let columns = own.without_fields_of(others);
                (!columns.is_empty()).then_some(Self::Columns(columns))
            }
            (Self::ColumnNames(own), Self::ColumnNames(others)) => {
                let names = own.without_names_of(others);
                (!names.is_empty()).then_some(Self::ColumnNames(names))
            }
            // One value, and it's theirs now.
            _ => None,
        }
    }

    pub(crate) const fn is_about_cells(&self) -> bool {
        match self {
            Self::Rows(_)
            | Self::Columns(_)
            | Self::ColumnNames(_)
            | Self::LineDefaults(_)
            | Self::Frozen(_)
            | Self::Filter(_)
            | Self::Sort(_) => true,
            Self::View(_) | Self::PageSetup(_) | Self::Protection(_) => false,
        }
    }
}

/// The settings of whole rows and columns that are cut.
pub(crate) struct CutSettings {
    rows: Option<LineRuns<RowSettings>>,
    columns: Option<LineRuns<ColumnSettings>>,
    column_names: Option<ColumnNames>,
}

impl LineDefaults {
    const fn summary_row(&self) -> SummaryPlace {
        if self.sums_up_above {
            SummaryPlace::Before
        } else {
            SummaryPlace::After
        }
    }

    const fn summary_column(&self) -> SummaryPlace {
        if self.sums_up_at_the_left {
            SummaryPlace::Before
        } else {
            SummaryPlace::After
        }
    }
}

impl SheetSettings {
    /// Returns the change that undoes this one; `None` when nothing is
    /// different.
    pub(crate) fn change(&mut self, change: SettingsChange) -> Option<SettingsChange> {
        match change {
            SettingsChange::Rows(patches) => {
                let place = self.line_defaults.summary_row();
                let undo = self.rows.change_with_groups(&patches, place);
                (!undo.is_empty()).then_some(SettingsChange::Rows(undo))
            }
            SettingsChange::Columns(patches) => {
                let place = self.line_defaults.summary_column();
                let undo = self.columns.change_with_groups(&patches, place);
                (!undo.is_empty()).then_some(SettingsChange::Columns(undo))
            }
            SettingsChange::ColumnNames(patch) => {
                let undo = self.column_names.change(&patch)?;
                (!undo.is_empty()).then_some(SettingsChange::ColumnNames(undo))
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
            SettingsChange::Sort(sort) => {
                replace_if_new(&mut self.sort, sort).map(SettingsChange::Sort)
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
            SettingsChange::ColumnNames(patch) => self.column_names.has(patch),
            SettingsChange::LineDefaults(defaults) => self.line_defaults == *defaults,
            SettingsChange::View(view) => self.view == *view,
            SettingsChange::Frozen(frozen) => self.frozen == *frozen,
            SettingsChange::Filter(filter) => self.filter == *filter,
            SettingsChange::Sort(sort) => self.sort == *sort,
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
                !self.column_names.is_empty(),
                SettingsChange::ColumnNames(self.column_names.to_patch()),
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
            differs(self.sort.is_some(), SettingsChange::Sort(self.sort)),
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
            Shift::Cut(cut) => self.cut_and_paste(cut, &mut undo),
            Shift::Part(_) => {}
        }

        let (column_names, lost_names) = self.column_names.after_shift(shift);
        self.column_names = column_names;
        undo.extend((!lost_names.is_empty()).then_some(SettingsChange::ColumnNames(lost_names)));

        undo.extend(follow(
            &mut self.filter,
            |own| own.after_shift(shift),
            |own| own.after_shift(back),
            SettingsChange::Filter,
        ));
        undo.extend(follow(
            &mut self.sort,
            |own| own.after_shift(shift),
            |own| own.after_shift(back),
            SettingsChange::Sort,
        ));

        let page_setup = self.page_setup.after_shift(shift);
        let page_setup_back = page_setup.after_shift(back);
        let page_setup_before = std::mem::replace(&mut self.page_setup, page_setup);
        if page_setup_back != page_setup_before {
            undo.push(SettingsChange::PageSetup(Box::new(page_setup_before)));
        }

        undo
    }

    /// Only whole rows and columns take their settings along, as in Excel.
    fn cut_and_paste(&mut self, cut: Cut, undo: &mut Vec<SettingsChange>) {
        let [source, target] = [cut.source(), cut.target()]
            .map(|area| [area.lines(Axis::Row), area.lines(Axis::Column)]);
        if source[1].is_whole_sheet() {
            let place = self.line_defaults.summary_row();
            let lost = self
                .rows
                .cut_and_paste_with_groups(source[0], target[0], place);
            undo.extend((!lost.is_empty()).then_some(SettingsChange::Rows(lost)));
        }
        if source[0].is_whole_sheet() {
            let place = self.line_defaults.summary_column();
            let lost = self
                .columns
                .cut_and_paste_with_groups(source[1], target[1], place);
            undo.extend((!lost.is_empty()).then_some(SettingsChange::Columns(lost)));
        }
    }

    fn shift_lines(&mut self, shift: LineShift, undo: &mut Vec<SettingsChange>) {
        match shift.axis() {
            Axis::Row => {
                let place = self.line_defaults.summary_row();
                let lost = self.rows.shift_with_groups(shift, place);
                undo.extend((!lost.is_empty()).then_some(SettingsChange::Rows(lost)));
            }
            Axis::Column => {
                let place = self.line_defaults.summary_column();
                let lost = self.columns.shift_with_groups(shift, place);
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
    /// For a cut to another sheet. Returns also what an undo has to change on this sheet
    /// after it has cut the cells back.
    pub(crate) fn cut(&mut self, cut: Cut) -> (CutSettings, Vec<SettingsChange>) {
        let (rows, columns) = (
            cut.source().lines(Axis::Row),
            cut.source().lines(Axis::Column),
        );
        let mut undo = Vec::new();
        let cut_rows = columns.is_whole_sheet().then(|| {
            let place = self.line_defaults.summary_row();
            let (taken, lost) = self.rows.cut_with_groups(rows, place);
            undo.extend((!lost.is_empty()).then_some(SettingsChange::Rows(lost)));
            taken
        });
        let cut_columns = rows.is_whole_sheet().then(|| {
            let place = self.line_defaults.summary_column();
            let (taken, lost) = self.columns.cut_with_groups(columns, place);
            undo.extend((!lost.is_empty()).then_some(SettingsChange::Columns(lost)));
            taken
        });
        let cut_names = rows.is_whole_sheet().then(|| {
            let taken = self.column_names.cut(columns);
            // All of them: the other sheet doesn't take a name that it has already.
            let own = taken.to_patch();
            undo.extend((!own.is_empty()).then_some(SettingsChange::ColumnNames(own)));
            taken
        });

        let settings = CutSettings {
            rows: cut_rows,
            columns: cut_columns,
            column_names: cut_names,
        };
        (settings, undo)
    }

    /// Returns what an undo has to change after it has cut the cells back.
    pub(crate) fn paste(&mut self, cut: Cut, settings: CutSettings) -> Vec<SettingsChange> {
        let landing = cut.target();
        let mut undo = Vec::new();
        if let Some(rows) = settings.rows {
            let (place, lines) = (self.line_defaults.summary_row(), landing.lines(Axis::Row));
            let lost = self.rows.paste_with_groups(&rows, lines, place);
            undo.extend((!lost.is_empty()).then_some(SettingsChange::Rows(lost)));
        }

        if let Some(columns) = settings.columns {
            let place = self.line_defaults.summary_column();
            let lines = landing.lines(Axis::Column);
            let lost = self.columns.paste_with_groups(&columns, lines, place);
            undo.extend((!lost.is_empty()).then_some(SettingsChange::Columns(lost)));
        }

        if let Some(names) = settings.column_names {
            let lost = self.column_names.paste(&names, cut);
            undo.extend((!lost.is_empty()).then_some(SettingsChange::ColumnNames(lost)));
        }

        undo
    }
}

/// Returns what an undo has to put back, when moving the cells back doesn't restore it.
fn follow<T: PartialEq>(
    own: &mut Option<T>,
    shift: impl Fn(&T) -> Option<T>,
    back: impl Fn(&T) -> Option<T>,
    change: impl FnOnce(Option<T>) -> SettingsChange,
) -> Option<SettingsChange> {
    let after = own.as_ref().and_then(shift);
    let restored = after.as_ref().and_then(back);
    let before = std::mem::replace(own, after);
    (restored != before).then(|| change(before))
}

/// Returns the value from before, or `None` when nothing changes.
fn replace_if_new<T: PartialEq>(value: &mut T, new_value: T) -> Option<T> {
    (*value != new_value).then(|| std::mem::replace(value, new_value))
}

const CHANGE_NAMES: [&str; 10] = [
    "rows",
    "columns",
    "columnNames",
    "lineDefaults",
    "view",
    "frozen",
    "filter",
    "sort",
    "pageSetup",
    "protection",
];

/// An object with the one setting that changes, such as `{"frozen":{"rowCount":2}}`.
/// `null` takes a filter, a sort or a protection away.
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
            Some("columnNames") => Self::ColumnNames(fields.field("columnNames")),
            Some("lineDefaults") => Self::LineDefaults(fields.field("lineDefaults")),
            Some("view") => Self::View(fields.field("view")),
            Some("frozen") => Self::Frozen(fields.field("frozen")),
            Some("filter") => Self::Filter(fields.field("filter")),
            Some("sort") => Self::Sort(fields.field("sort")),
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
            Self::ColumnNames(patch) => object.field_always("columnNames", patch),
            Self::LineDefaults(defaults) => object.field_always("lineDefaults", defaults),
            Self::View(view) => object.field_always("view", view),
            Self::Frozen(frozen) => object.field_always("frozen", frozen),
            Self::Filter(filter) => object.field_always("filter", filter),
            Self::Sort(sort) => object.field_always("sort", sort),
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
