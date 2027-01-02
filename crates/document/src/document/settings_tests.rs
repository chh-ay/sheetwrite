use sheetwrite_base::{Area, Axis, CellPos, Col, Cut, LineShift, Lines, Shift};

use super::tests::{area, cell, changes, id, link, note, on_sheet, pivot, put_on, Random};
use super::{Document, DocumentChanges, DocumentRefusal};
use crate::areas::Areas;
use crate::change::after_earlier_lines::{AfterEarlier, EarlierLines};
use crate::change::edit_part::InPlaceChange;
use crate::change::{CellChange, Change};
use crate::column_id::ColumnName;
use crate::column_names::{ColumnNameChange, ColumnNamePatch, NamedColumn};
use crate::filter::{DynamicFilter, FilterCondition};
use crate::formula::a1_text::A1Text;
use crate::frozen_panes::{FrozenColumnCount, FrozenPanes, FrozenRowCount};
use crate::ids::{ObjectScope, SheetId};
use crate::line_runs::LineRuns;
use crate::line_settings::{ColumnPatch, HeightInPoints, HeightSource, RowHeight, RowPatch};
use crate::line_settings::{GroupDepth, WidthInDigits};
use crate::link::LinkTarget;
use crate::moved_cells::{MadeBy, MovedCells};
use crate::named_view::{
    NamedView, SheetCondition, SheetConditions, SheetViewFilter, ViewFilter, ViewFilters,
};
use crate::object::change::ObjectChange;
use crate::object::change::ObjectChanges;
use crate::object::change::ObjectKey;
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::on_demand_object::OnDemandObject;
use crate::page_setup::{PageBreaks, PageSetup, TitleColumns, TitleRows};
use crate::pivot::PivotSource;
use crate::sheet_area::SheetArea;
use crate::sheet_cell::SheetCell;
use crate::sheet_filter::{FilterColumn, FilterColumns, SheetFilter};
use crate::sheet_settings::SettingsChange;
use crate::sheet_sort::SheetSort;
use crate::sheet_view::SheetView;
use crate::short_text::ShortText;
use crate::sort_keys::{SortBy, SortKey, SortKeys, ValueOrder};
use crate::tabs::{SheetKind, SheetVisibility, TabChange, TabRefusal};

fn sheet(id: &str) -> SheetId {
    SheetId::new(id).unwrap()
}

fn two_sheets() -> Document {
    Document::with_sheets(&["s1", "s2"])
}

fn tab_changes(tabs: Vec<TabChange>) -> DocumentChanges {
    DocumentChanges {
        tabs,
        ..DocumentChanges::default()
    }
}

fn settings_change(sheet_id: &str, change: SettingsChange) -> DocumentChanges {
    DocumentChanges {
        settings: vec![(sheet(sheet_id), change)],
        ..DocumentChanges::default()
    }
}

fn of_lines(rows: Lines, columns: Lines) -> Area {
    Area::new(
        cell(rows.first(), columns.first()),
        cell(rows.last(), columns.last()),
    )
}

fn frozen(rows: u32, columns: u32) -> SettingsChange {
    SettingsChange::Frozen(FrozenPanes {
        rows: FrozenRowCount::new(rows),
        columns: FrozenColumnCount::new(columns),
    })
}

#[test]
fn a_removed_sheet_takes_what_is_on_it_and_its_undo_brings_it_back() {
    let mut document = two_sheets();
    let to = |sheet_id, at| {
        LinkTarget::Cells(SheetArea {
            sheet_id: sheet(sheet_id),
            area: at,
        })
    };

    let at = area((0, 0), (1, 1));
    let areas = || Areas::new(vec![at]).unwrap();
    document
        .change_as_this_person(changes(vec![
            put_on(&on_sheet("s1"), note("n1", cell(0, 0))),
            put_on(&on_sheet("s2"), note("n2", cell(0, 0))),
            put_on(&on_sheet("s2"), link("l1", areas(), to("s1", at))),
            put_on(&on_sheet("s2"), link("l2", areas(), to("s2", at))),
        ]))
        .unwrap();
    document
        .change_as_this_person(settings_change("s1", frozen(2, 1)))
        .unwrap();

    let before = document.clone();
    let remove = |id| TabChange::Remove {
        sheet_id: sheet(id),
    };
    let undo = document
        .change_as_this_person(tab_changes(vec![remove("s1")]))
        .unwrap();

    assert_eq!(document.settings(&sheet("s1")), None);
    let ids: Vec<_> = document
        .objects()
        .all()
        .map(|(scope, object)| (scope.clone(), object.id().as_str().to_owned()))
        .collect();
    let on_s2 = |id: &str| (ObjectScope::Sheet(sheet("s2")), id.to_owned());
    assert_eq!(ids, [on_s2("n2"), on_s2("l1"), on_s2("l2")]);
    let broken = link("l1", areas(), LinkTarget::Broken);
    assert!(document
        .objects()
        .all()
        .any(|(_, object)| **object == broken));

    let after = document.clone();
    let redo = document.change_as_this_person(undo).unwrap();
    assert_eq!(document, before);

    document.change_as_this_person(redo).unwrap();
    assert_eq!(document, after);

    // The last sheet can't go with the other changes, so none of them is made.
    let mut last = settings_change("s2", frozen(1, 1));
    last.tabs = vec![TabChange::Show {
        sheet_id: sheet("s2"),
        visibility: SheetVisibility::Hidden,
    }];
    let refusal = Err(DocumentRefusal::Tab(TabRefusal::NoVisibleSheet));
    assert_eq!(document.change_as_this_person(last), refusal);
    assert_eq!(document, after);

    let mut to_unknown = settings_change("s2", frozen(1, 1));
    to_unknown.settings.push((sheet("s1"), frozen(1, 1)));
    let refusal = Err(DocumentRefusal::NoSuchSheet(sheet("s1")));
    assert_eq!(document.change_as_this_person(to_unknown), refusal);
    assert_eq!(document, after);
}

#[test]
fn a_dashboard_refuses_cells_lines_and_what_stands_on_them() {
    let mut document = Document::with_sheets_of_kind(SheetKind::Dashboard, &["d1"]);
    let without_cells = DocumentRefusal::SheetWithoutCells(sheet("d1"));

    let cleared = InPlaceChange::from(CellChange::ClearCells(SheetArea {
        sheet_id: sheet("d1"),
        area: area((0, 0), (0, 0)),
    }));
    assert_eq!(cleared.check_sheets(&document), Err(without_cells.clone()));

    let frozen_line = settings_change("d1", frozen(1, 0));
    // Asked before too: a cut moves its cells first and then changes settings.
    let asked = InPlaceChange::from(frozen_line.clone()).check_sheets(&document);
    assert_eq!(asked, Err(without_cells.clone()));
    assert_eq!(
        document.change_as_this_person(frozen_line),
        Err(without_cells)
    );

    let note_on_cell = note("n1", cell(0, 0));
    let key = ObjectKey::of(&note_on_cell, &on_sheet("d1"));
    assert_eq!(
        document.refusal_of(vec![put_on(&on_sheet("d1"), note_on_cell)]),
        Some(ObjectRefusal::WrongKindOfSheet(key))
    );

    let view = SettingsChange::View(SheetView {
        hides_grid_lines: true,
        ..SheetView::default()
    });
    assert!(document
        .change_as_this_person(settings_change("d1", view))
        .is_ok());
}

#[test]
fn new_objects_are_on_sheets_that_exist_and_point_to_them() {
    let at = area((0, 0), (1, 1));
    let link_to = |sheet_id| {
        let cells = SheetArea {
            sheet_id: sheet(sheet_id),
            area: at,
        };
        let areas = Areas::new(vec![at]).unwrap();
        link("l1", areas, LinkTarget::Cells(cells))
    };
    let removing = |object: ObjectChange| DocumentChanges {
        tabs: vec![TabChange::Remove {
            sheet_id: sheet("s1"),
        }],
        ..changes(vec![object])
    };

    let before = two_sheets();
    for (change, missing) in [
        (changes(vec![put_on(&on_sheet("s9"), link_to("s1"))]), "s9"),
        (removing(put_on(&on_sheet("s1"), link_to("s2"))), "s1"),
    ] {
        let mut document = before.clone();
        let refusal = Err(DocumentRefusal::NoSuchSheet(sheet(missing)));
        assert_eq!(document.change_as_this_person(change), refusal);
        assert_eq!(document, before);
    }

    for change in [
        changes(vec![put_on(&on_sheet("s2"), link_to("s9"))]),
        removing(put_on(&on_sheet("s2"), link_to("s1"))),
    ] {
        let mut document = before.clone();
        let undo = document.change_as_this_person(change).unwrap();
        let objects: Vec<_> = document.objects().all().collect();
        let areas = Areas::new(vec![at]).unwrap();
        let broken = link("l1", areas, LinkTarget::Broken);
        assert_eq!(objects, [(&on_sheet("s2"), &broken.into())]);

        document.change_as_this_person(undo).unwrap();
        assert_eq!(document, before);
    }
}

#[test]
fn a_pivot_is_not_put_on_a_missing_sheet() {
    let pivot_on = |sheet_id| {
        let cells = SheetArea {
            sheet_id: sheet("s2"),
            area: area((5, 0), (9, 1)),
        };
        let start_cell = SheetCell {
            sheet_id: sheet(sheet_id),
            cell: cell(0, 0),
        };
        changes(vec![put_on(
            &ObjectScope::Workbook,
            pivot("p", &cells, &start_cell),
        )])
    };

    let mut document = two_sheets();
    let refusal = Err(DocumentRefusal::NoSuchSheet(sheet("s9")));
    assert_eq!(document.change_as_this_person(pivot_on("s9")), refusal);

    // One that is there already stays as it was.
    document.change_as_this_person(pivot_on("s1")).unwrap();
    let before = document.clone();
    assert_eq!(document.change_as_this_person(pivot_on("s9")), refusal);
    assert_eq!(document, before);

    let mut with_removal = pivot_on("s1");
    with_removal.tabs = vec![TabChange::Remove {
        sheet_id: sheet("s1"),
    }];
    let on_removed = Err(DocumentRefusal::NoSuchSheet(sheet("s1")));
    assert_eq!(document.change_as_this_person(with_removal), on_removed);
    assert_eq!(document, before);
}

#[test]
fn a_removed_sheet_takes_its_pivots_and_leaves_those_that_read_it() {
    let pivot_at = |id: &str, reads, sheet_id| {
        let cells = SheetArea {
            sheet_id: sheet(reads),
            area: area((5, 0), (9, 1)),
        };
        let start_cell = SheetCell {
            sheet_id: sheet(sheet_id),
            cell: cell(0, 0),
        };
        put_on(&ObjectScope::Workbook, pivot(id, &cells, &start_cell))
    };

    let mut document = two_sheets();
    let pivots = vec![
        pivot_at("elsewhere", "s2", "s2"),
        pivot_at("on it", "s2", "s1"),
        pivot_at("reads it", "s1", "s2"),
    ];
    document.change_as_this_person(changes(pivots)).unwrap();

    let before = document.clone();
    let remove = TabChange::Remove {
        sheet_id: sheet("s1"),
    };
    let undo = document
        .change_as_this_person(tab_changes(vec![remove]))
        .unwrap();

    let left: Vec<_> = document
        .objects()
        .all()
        .map(|(_, object)| {
            let is_broken = matches!(
                object.on_demand(),
                Some(OnDemandObject::Pivot(pivot)) if matches!(pivot.source, PivotSource::Broken(_))
            );
            (object.id().as_str(), is_broken)
        })
        .collect();
    assert_eq!(left, [("elsewhere", false), ("reads it", true)]);

    document.change_as_this_person(undo).unwrap();
    assert_eq!(document, before);
}

#[test]
fn views_of_a_sheet_have_different_names() {
    let view = |view_id: &str, name: &str| {
        OnDemandObject::NamedView(NamedView {
            id: id(view_id),
            name: ShortText::new(name).unwrap(),
            filters: ViewFilters::new(Vec::new()).unwrap(),
        })
        .into()
    };

    let mut document = two_sheets();
    let first = vec![
        put_on(&on_sheet("s1"), view("v1", "Open")),
        put_on(&on_sheet("s2"), view("v1", "Open")),
    ];
    document.change_as_this_person(changes(first)).unwrap();

    let same_name = vec![put_on(&on_sheet("s1"), view("v2", "OPEN"))];
    let refusal = document
        .change_as_this_person(changes(same_name))
        .unwrap_err();
    assert!(matches!(
        refusal,
        DocumentRefusal::Object(ObjectRefusal::NameTaken(key)) if key.id == id("v1")
    ));
}

impl Random {
    fn lines(&mut self, axis: Axis) -> Lines {
        Lines::new(axis, self.below(10), 1 + self.below(4)).unwrap()
    }

    fn may(&mut self) -> bool {
        self.below(2) == 1
    }

    fn settings(&mut self) -> SettingsChange {
        match self.below(9) {
            0 => {
                let points = HeightInPoints::new([12.5, 40.0][usize::from(self.may())]).unwrap();
                let height = RowHeight {
                    points,
                    source: HeightSource::Set,
                };
                let patch = RowPatch {
                    height: self.may().then_some(Some(height)),
                    is_hidden: self.may().then_some(true),
                    group_depth: self.may().then_some(GroupDepth::new(1)),
                    // Formatted as plain, which isn't the same as without a format.
                    format: self.may().then(|| Some(Box::default())),
                    ..RowPatch::default()
                };
                SettingsChange::Rows(LineRuns::new([(self.lines(Axis::Row), patch)]).unwrap())
            }
            1 => {
                let patch = ColumnPatch {
                    width: Some(WidthInDigits::new(f64::from(self.below(3) * 10))),
                    ..ColumnPatch::default()
                };
                let lines = self.lines(Axis::Column);
                SettingsChange::Columns(LineRuns::new([(lines, patch)]).unwrap())
            }
            2 => frozen(self.below(5), self.below(4)),
            3 => SettingsChange::PageSetup(Box::new(self.page_setup())),
            4 | 5 => SettingsChange::ColumnNames(self.column_name()),
            6 => SettingsChange::Sort(Some(self.sort())),
            _ => SettingsChange::Filter(Some(self.filter())),
        }
    }

    fn column_name(&mut self) -> ColumnNamePatch {
        let text = ["price", "stock", "unit"][usize::try_from(self.below(3)).unwrap()];
        let name = ColumnName::new(text).unwrap();
        let change = if self.below(5) == 0 {
            ColumnNameChange::Remove(name)
        } else {
            let column = Col::new(self.below(10)).unwrap();
            ColumnNameChange::Put(NamedColumn { name, column })
        };

        ColumnNamePatch::new(vec![change]).unwrap()
    }

    fn view(&mut self) -> DocumentObject {
        let filter = self.filter();
        let conditions = filter
            .columns()
            .as_slice()
            .iter()
            .map(|own| SheetCondition {
                column: own.column,
                condition: FilterCondition::Dynamic(DynamicFilter::Today),
            });
        let sheet = SheetViewFilter {
            conditions: SheetConditions::new(conditions.collect()).unwrap(),
            sort_keys: self.sort().keys().clone(),
        };

        OnDemandObject::NamedView(NamedView {
            id: id("v1"),
            name: ShortText::new("Mine").unwrap(),
            filters: ViewFilters::new(vec![ViewFilter::Sheet(sheet)]).unwrap(),
        })
        .into()
    }

    fn page_setup(&mut self) -> PageSetup {
        let (rows, columns) = (self.lines(Axis::Row), self.lines(Axis::Column));
        let first_break = 1 + self.below(8);
        PageSetup {
            areas: Areas::new(vec![of_lines(rows, columns)]),
            title_rows: TitleRows::new(rows.first(), rows.last()),
            title_columns: TitleColumns::new(columns.first(), columns.last()),
            row_breaks: PageBreaks::new(vec![first_break, first_break + 1, first_break + 4]),
            column_breaks: PageBreaks::new(vec![first_break]),
            ..PageSetup::default()
        }
    }

    fn filter(&mut self) -> SheetFilter {
        let first = cell(self.below(8), self.below(5));
        let last = CellPos {
            row: cell(first.row.index() + 1 + self.below(8), 0).row,
            col: Col::new(first.col.index() + 2).unwrap(),
        };
        let columns = [first.col, last.col].map(|column| FilterColumn {
            column,
            condition: None,
            hides_button: true,
        });
        let filtered = FilterColumns::new(columns.to_vec()).unwrap();
        SheetFilter::new(Area::new(first, last), filtered).unwrap()
    }

    fn sort(&mut self) -> SheetSort {
        let area = self.filter().area();
        let keys = [area.last().col, area.first().col].map(|column| SortKey {
            column,
            by: SortBy::Value(ValueOrder {
                custom_list: None,
                is_case_sensitive: false,
            }),
            is_descending: true,
        });
        SheetSort::new(area, SortKeys::new(keys.to_vec()).unwrap()).unwrap()
    }

    /// Often of whole rows or columns, which take their settings along.
    fn line_cut(&mut self) -> Cut {
        let axis = [Axis::Row, Axis::Column][usize::from(self.may())];
        let lines = self.lines(axis);
        let whole = Lines::new(axis.other(), 0, axis.other().length()).unwrap();
        let (source, to) = match axis {
            Axis::Row => (of_lines(lines, whole), cell(self.below(10), 0)),
            Axis::Column => (of_lines(whole, lines), cell(0, self.below(10))),
        };

        Cut::new(source, to).unwrap()
    }
}

/// One hides the last visible row, the other makes the group. The server takes them in
/// one order, and each person has made the own change first.
#[test]
fn a_group_that_two_people_close_together_is_closed_for_both() {
    let of_rows = |first: u32, last: u32, patch: RowPatch| {
        let lines = Lines::between(Axis::Row, first, last).unwrap();
        settings_change("s1", SettingsChange::Rows(LineRuns::alike([lines], patch)))
    };
    let hide = |first, last| {
        let patch = RowPatch {
            is_hidden: Some(true),
            ..RowPatch::default()
        };
        of_rows(first, last, patch)
    };
    let group = || {
        let patch = RowPatch {
            group_depth: Some(GroupDepth::new(1)),
            ..RowPatch::default()
        };
        of_rows(2, 5, patch)
    };

    for in_order in [[hide(5, 5), group()], [group(), hide(5, 5)]] {
        let mut start = two_sheets();
        start.change_as_this_person(hide(2, 4)).unwrap();

        let screens = [0, 1].map(|own: usize| {
            let mut screen = start.clone();
            let undo = screen.change_as_this_person(in_order[own].clone()).unwrap();
            screen.change_as_this_person(undo).unwrap();
            assert_eq!(screen, start);

            for (place, change) in in_order.iter().enumerate() {
                let made_by = [MadeBy::Peer, MadeBy::ThisPerson][usize::from(place == own)];
                screen.change_made_by(change.clone(), made_by).unwrap();
            }
            screen
        });

        assert_eq!(screens[0], screens[1]);
        let rows = &screens[0].settings(&sheet("s1")).unwrap().rows;
        assert!(rows.get(6).unwrap().has_collapsed_group);
    }
}

#[test]
fn undoing_a_move_restores_the_settings() {
    let mut random = Random(11);
    let (own, other) = (sheet("s1"), sheet("s2"));
    let mut kept_count = 0;
    for round in 0..4_000 {
        let mut document = two_sheets();
        for _ in 0..random.below(9) {
            let sheet_id = ["s1", "s2"][usize::from(random.may())];
            let change = settings_change(sheet_id, random.settings());
            document.change_as_this_person(change).unwrap();
        }

        let view = put_on(&on_sheet("s1"), random.view());
        document.change_as_this_person(changes(vec![view])).unwrap();

        let before = document.clone();
        let moved = match random.below(4) {
            0 => MovedCells::cut(&own, &other, random.line_cut()),
            1 => MovedCells::on_sheet(&own, Shift::Cut(random.line_cut())),
            _ => MovedCells::on_sheet(&own, random.shift()),
        };

        let taken_back = document
            .move_cells(&moved, ObjectChanges::default(), &A1Text)
            .unwrap();
        document.take_back(&moved, taken_back);
        assert_eq!(document, before, "round {round}: {moved:?}");

        let outcome = document
            .move_cells(&moved, ObjectChanges::default(), &A1Text)
            .unwrap();
        let after = document.clone();
        kept_count += u32::from(!outcome.not_restored_by_moving_back.settings.is_empty());

        document
            .move_cells(&moved.reversed(), ObjectChanges::default(), &A1Text)
            .unwrap();
        document
            .change_as_this_person(outcome.not_restored_by_moving_back)
            .unwrap();
        assert_eq!(document, before, "round {round}: {moved:?}");

        document
            .move_cells(&moved, ObjectChanges::default(), &A1Text)
            .unwrap();
        assert_eq!(document, after, "round {round}: {moved:?}");
    }

    assert!(kept_count > 300, "{kept_count}");
}

/// What is left of a change of settings on "s1" after somebody else's edit of lines
/// there, and whether a part is gone.
fn after_earlier(change: SettingsChange, edit: LineShift) -> Option<(DocumentChanges, bool)> {
    let earlier = EarlierLines {
        sheet_id: &sheet("s1"),
        edit,
        formulas: &A1Text,
    };
    let after = Change::Document(settings_change("s1", change)).after(earlier);
    let AfterEarlier::Left {
        changes,
        is_shortened,
    } = after.unwrap()
    else {
        return None;
    };
    let [Change::Document(left)] = &*changes else {
        panic!("{changes:?}");
    };

    Some((left.clone(), is_shortened))
}

#[test]
fn a_waiting_height_goes_with_its_row() {
    let hide = |first, last| {
        let patch = RowPatch {
            is_hidden: Some(true),
            ..RowPatch::default()
        };
        let lines = Lines::between(Axis::Row, first, last).unwrap();
        SettingsChange::Rows(LineRuns::new([(lines, patch)]).unwrap())
    };
    let second = Lines::new(Axis::Row, 1, 1).unwrap();
    let left = |change, edit| {
        let (after, is_shortened) = after_earlier(change, edit)?;
        Some((after.settings[0].1.clone(), is_shortened))
    };

    let (insert, remove) = (LineShift::Insert(second), LineShift::Remove(second));
    assert_eq!(left(hide(4, 4), insert), Some((hide(5, 5), false)));
    assert_eq!(left(hide(4, 4), remove), Some((hide(3, 3), false)));
    assert_eq!(left(hide(0, 4), remove), Some((hide(0, 3), true)));
    assert_eq!(left(hide(1, 1), remove), None);
}

/// At the end of a new group, only the order tells whether an inserted row is in it.
fn is_inserted_at_an_end(change: &SettingsChange, edit: LineShift) -> bool {
    let (SettingsChange::Rows(patches), LineShift::Insert(inserted)) = (change, edit) else {
        return false;
    };
    patches.iter().any(|(lines, patch)| {
        let ends = [lines.first(), lines.last() + 1];
        patch.group_depth.is_some()
            && inserted.axis() == Axis::Row
            && ends.contains(&inserted.first())
    })
}

/// Everybody ends up with the same sheet, whoever's edit the server took first.
#[test]
fn a_waiting_change_does_what_it_would_have_done_before_the_lines() {
    let mut random = Random(29);
    let own = sheet("s1");
    let mut compared_count = 0;
    for round in 0..4_000 {
        let mut first = two_sheets();
        for _ in 0..random.below(5) {
            first
                .change_as_this_person(settings_change("s1", random.settings()))
                .unwrap();
        }

        let Shift::Lines(edit) = random.shift() else {
            continue;
        };
        let change = random.settings();
        let Some((left, _)) = after_earlier(change.clone(), edit) else {
            continue;
        };
        if is_inserted_at_an_end(&change, edit) {
            continue;
        }

        let moved = MovedCells::on_sheet(&own, Shift::Lines(edit));
        let mut second = first.clone();
        first
            .change_as_this_person(settings_change("s1", change.clone()))
            .unwrap();
        first
            .move_cells(&moved, ObjectChanges::default(), &A1Text)
            .unwrap();
        second
            .move_cells(&moved, ObjectChanges::default(), &A1Text)
            .unwrap();
        second.change_as_this_person(left).unwrap();
        assert_eq!(first, second, "round {round}: {change:?}, {edit:?}");
        compared_count += 1;
    }

    assert!(compared_count > 1_500, "{compared_count}");
}
