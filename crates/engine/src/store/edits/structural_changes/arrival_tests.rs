//! Others' edits arrive one by one while several of mine wait. What is left of mine has to
//! mean the same rows and columns, and both orders have to give the same workbook.

use std::collections::{BTreeMap, BTreeSet};

use sheetwrite_base::{Area, Axis, LineShift, Lines, Shift};
use sheetwrite_document::{Change, PassedEdit, RowSort};

use super::carried_tests::{new_text, plain_sheets, sheets_with_formulas};
use super::tests::{everything, random_line_shift, random_sort_or_cut, shift_on};
use crate::convert::usize_from_u32;
use crate::store::edits::made_changes::tests::Random;
use crate::store::object_formulas::ObjectFormulas;
use crate::store::CellStore;

const STORIES: u64 = 3_000;

struct Story {
    text: String,
    theirs: Vec<Change>,
    mine: Vec<Vec<Change>>,
}

fn story(seed: u64) -> Story {
    let mut random = Random(seed);
    let mut text = format!("story {seed}");

    let mut their_sheets = plain_sheets();
    let mut theirs = Vec::new();
    for _ in 0..=random.below(3) {
        let edit = shift_on("s1", random_line_shift(&mut random, &their_sheets, 0));
        their_sheets
            .make_confirmed(std::slice::from_ref(&edit))
            .unwrap();
        text.push_str(&format!("\ntheirs {edit:?}"));
        theirs.push(edit);
    }

    let mut my_sheets = plain_sheets();
    let mut mine = Vec::new();
    for typed in ["first", "second", "third"] {
        let mut edit = Vec::new();
        for number in 0..random.below(3) {
            let change = random_part(&mut random, &my_sheets, number == 0);
            my_sheets
                .make_confirmed(std::slice::from_ref(&change))
                .unwrap();
            edit.push(change);
        }
        let written = new_text(&mut random, &my_sheets, typed);
        my_sheets
            .make_confirmed(std::slice::from_ref(&written))
            .unwrap();
        text.push_str(&format!("\nmine {edit:?}, then {typed}"));
        mine.extend([edit, vec![written]]);
    }

    Story { text, theirs, mine }
}

/// A sort only begins an edit: [`sorted_from_the_start`] looks for it there.
fn random_part(random: &mut Random, sheets: &CellStore, is_first: bool) -> Change {
    let lines = shift_on("s1", random_line_shift(random, sheets, 0));
    if random.below(3) > 0 {
        return lines;
    }

    let other = random_sort_or_cut(random, sheets);
    if is_first || !matches!(other, Change::Permute(_)) {
        other
    } else {
        lines
    }
}

/// The rows and columns of the first sheet by names that stay with them.
#[derive(Clone)]
struct Named {
    rows: Vec<u32>,
    columns: Vec<u32>,
}

/// A row or a column, by its name.
type Line = (bool, u32);
/// A cell by the sheet and the names of its row and column.
type NamedCell = (bool, u32, u32);

/// What an edit does, by names.
#[derive(Debug, Default)]
struct Meaning {
    inserted: BTreeSet<Line>,
    removed: BTreeSet<Line>,
    /// The lines of each move.
    moved: Vec<BTreeSet<Line>>,
    typed: BTreeSet<NamedCell>,
    /// Each cut cell and where it goes. An edit can cut a cell twice.
    cut: BTreeSet<(NamedCell, NamedCell)>,
    /// Which row comes to the place of another one.
    sorted_rows: BTreeMap<u32, u32>,
    sorted_columns: BTreeSet<u32>,
    /// On the second sheet, places stand for names.
    is_sort_on_first: bool,
}

impl Named {
    fn new() -> Self {
        let cells = &plain_sheets().sheets[0].cells;
        let names = |count: usize| (0..u32::try_from(count).unwrap()).collect();
        Self {
            rows: names(cells.row_count()),
            columns: names(cells.n_cols()),
        }
    }

    fn has(&self, (is_row, name): Line) -> bool {
        if is_row { &self.rows } else { &self.columns }.contains(&name)
    }

    /// Cells of the second sheet are named by their places: no story moves its lines.
    fn cell(&self, is_first: bool, row: u32, column: u32) -> NamedCell {
        if is_first {
            let names = [(&self.rows, row), (&self.columns, column)]
                .map(|(lines, at)| lines[usize_from_u32(at)]);
            (true, names[0], names[1])
        } else {
            (false, row, column)
        }
    }

    fn shift(&mut self, shift: LineShift, new: &mut u32, meaning: &mut Meaning) {
        let is_row = shift.axis() == Axis::Row;
        let names = if is_row {
            &mut self.rows
        } else {
            &mut self.columns
        };
        let places = |lines: Lines| usize_from_u32(lines.first())..=usize_from_u32(lines.last());

        match shift {
            LineShift::Insert(lines) => {
                let first = *new;
                *new += lines.count();
                let at = usize_from_u32(lines.first());
                names.splice(at..at, first..*new);
                meaning
                    .inserted
                    .extend((first..*new).map(|name| (is_row, name)));
            }
            LineShift::Remove(lines) => {
                let gone = names.drain(places(lines));
                meaning.removed.extend(gone.map(|name| (is_row, name)));
            }
            LineShift::Move(moved) => {
                let block: Vec<_> = names.drain(places(moved.from())).collect();
                meaning
                    .moved
                    .push(block.iter().map(|&name| (is_row, name)).collect());
                let at = usize_from_u32(moved.landing().first());
                names.splice(at..at, block);
            }
        }
    }

    /// Makes the edit. Its new lines get the names from `new` on.
    fn make(&mut self, edit: &[Change], mut new: u32) -> Meaning {
        let mut meaning = Meaning::default();

        for change in edit {
            match change {
                Change::Shift {
                    shift: Shift::Lines(lines),
                    ..
                } => self.shift(*lines, &mut new, &mut meaning),
                Change::Shift {
                    sheet,
                    shift: Shift::Cut(cut),
                } => {
                    let is_first = sheet.as_str() == "s1";
                    self.cut(
                        [is_first, is_first],
                        cut.source(),
                        cut.target(),
                        &mut meaning,
                    );
                }
                Change::CutToSheet {
                    source,
                    target,
                    cut,
                } => {
                    let sheets = [source, target].map(|sheet| sheet.as_str() == "s1");
                    self.cut(sheets, cut.source(), cut.target(), &mut meaning);
                }
                Change::Cells { first, .. } => {
                    let cell = self.cell(true, first.row.index(), first.col.index());
                    meaning.typed.insert(cell);
                }
                Change::Permute(sort) => self.sort(sort, &mut meaning),
                Change::Shift { .. }
                | Change::ScatteredCells { .. }
                | Change::ClearCells(_)
                | Change::Styles { .. }
                | Change::Document(_) => panic!("no story makes {change:?}"),
            }
        }

        meaning
    }

    fn sort(&self, sort: &RowSort, meaning: &mut Meaning) {
        let is_first = sort.sheet_id().as_str() == "s1";
        meaning.is_sort_on_first = is_first;

        let first = sort.rows().first();
        for (row, &from) in (first..).zip(sort.order().as_slice()) {
            let [to, source] = [row, first + from].map(|place| self.cell(is_first, place, 0).1);
            if to != source {
                meaning.sorted_rows.insert(to, source);
            }
        }

        let columns = sort.columns().iter();
        let places = columns.flat_map(|part| part.first()..=part.last());
        let names = places.map(|place| self.cell(is_first, 0, place).2);
        meaning.sorted_columns.extend(names);
    }

    fn cut(&self, on_first: [bool; 2], source: Area, target: Area, meaning: &mut Meaning) {
        let cells = |area: Area| {
            let [rows, columns] = [Axis::Row, Axis::Column].map(|axis| area.lines(axis));
            (rows.first()..=rows.last())
                .flat_map(move |row| (columns.first()..=columns.last()).map(move |at| (row, at)))
        };
        for ((row, column), (to_row, to_column)) in cells(source).zip(cells(target)) {
            meaning.cut.insert((
                self.cell(on_first[0], row, column),
                self.cell(on_first[1], to_row, to_column),
            ));
        }
    }
}

impl Meaning {
    /// All lines of the first sheet that the edit names.
    fn lines(&self) -> BTreeSet<Line> {
        let sources = self.cut.iter().map(|pair| &pair.0);
        let cells = sources.chain(self.cut.iter().map(|pair| &pair.1));
        let on_first = cells.chain(&self.typed).filter(|cell| cell.0);
        let of_cells = on_first.flat_map(|&(_, row, column)| [(true, row), (false, column)]);
        let rows = self.sorted_rows.keys().map(|&row| (true, row));
        let columns = self.sorted_columns.iter().map(|&column| (false, column));
        let of_sort = rows.chain(columns).filter(|_| self.is_sort_on_first);
        let moved = self.moved.iter().flatten();
        let of_lines = self.removed.iter().chain(moved).copied();
        of_lines.chain(of_cells).chain(of_sort).collect()
    }

    /// Whether `left` is the same edit without the lines that are gone from `now`.
    fn check(&self, left: &Self, is_made: bool, now: &Named) -> Result<(), String> {
        let is_there = |line: &Line| now.has(*line) || self.inserted.contains(line);
        let still = |lines: &BTreeSet<Line>| -> BTreeSet<Line> {
            lines.iter().copied().filter(is_there).collect()
        };
        if !is_made {
            // Others can also have put lines between its own. A move doesn't fit then, nor
            // a cut that is pasted over a part of itself.
            let sources: BTreeSet<_> = self.cut.iter().map(|pair| pair.0).collect();
            let is_onto_itself = self.cut.iter().any(|(_, to)| sources.contains(to));
            let is_all_there = self.lines().iter().all(is_there);
            let has_reason = !self.moved.is_empty() || is_onto_itself || !is_all_there;
            return has_reason
                .then_some(())
                .ok_or_else(|| "nothing it needs is gone".to_owned());
        }

        let columns: BTreeSet<_> = self
            .sorted_columns
            .iter()
            .copied()
            .filter(|&column| !self.is_sort_on_first || is_there(&(false, column)))
            .collect();
        let checks = [
            (left.inserted == self.inserted, "other lines are inserted"),
            (
                left.removed == still(&self.removed),
                "other lines are removed",
            ),
            (
                left.moved
                    .iter()
                    .all(|block| self.moved.iter().any(|whole| still(whole) == *block)),
                "other lines are moved",
            ),
            (left.typed == self.typed, "the text is in another cell"),
            (left.cut == self.cut, "other cells are cut"),
            (
                left.sorted_rows == self.sorted_rows,
                "rows are sorted in another way",
            ),
            (
                left.sorted_columns.is_superset(&columns),
                "a sorted column is missing",
            ),
        ];
        checks
            .into_iter()
            .find(|(is_right, _)| !is_right)
            .map_or(Ok(()), |(_, fault)| Err(fault.to_owned()))
    }
}

const fn is_cut_or_sort(change: &Change) -> bool {
    matches!(
        change,
        Change::Permute(_)
            | Change::CutToSheet { .. }
            | Change::Shift {
                shift: Shift::Cut(_),
                ..
            }
    )
}

fn sorted_column_count(edit: &[Change]) -> u32 {
    match edit {
        [Change::Permute(sort), ..] => sort.columns().iter().map(|part| part.count()).sum(),
        _ => 0,
    }
}

/// An edit of mine that names the columns from the start that others moved between those
/// that it sorts.
struct SortedAlong {
    index: usize,
    edit: Vec<Change>,
}

/// `edit` with the columns that `sort`, which is left of it, takes along by now. `None`
/// when others have just inserted them, so that they weren't there.
fn sorted_from_the_start(
    edit: &[Change],
    sort: &Change,
    passed_by: &[Vec<Change>],
    formulas: &ObjectFormulas<'_>,
) -> Option<Vec<Change>> {
    let mut in_my_places = vec![sort.clone()];
    for past in passed_by.iter().rev() {
        let back = PassedEdit::taking_back(past);
        in_my_places = PassedEdit::new(&in_my_places, back, formulas).unwrap().left;
    }

    let has_more = sorted_column_count(&in_my_places) > sorted_column_count(edit);
    in_my_places.extend_from_slice(&edit[1..]);
    has_more.then_some(in_my_places)
}

struct BothWays {
    /// An edit that doesn't mean what it did.
    fault: Option<String>,
    theirs_first: Vec<String>,
    mine_first: Vec<String>,
    /// Whether a cut or sort of mine wasn't made. My edits alone leave the cells in other
    /// places then.
    is_dropped: bool,
    sorted_along: Option<SortedAlong>,
}

fn made_both_ways(theirs: &[Change], mine: &[Vec<Change>], texts: [&str; 3]) -> BothWays {
    let mut theirs_first = sheets_with_formulas(texts);
    let mut mine_first = sheets_with_formulas(texts);
    let mut my_lines = Named::new();
    let mut meanings = Vec::new();
    for (index, edit) in mine.iter().enumerate() {
        mine_first.make_confirmed(edit).unwrap();
        meanings.push(my_lines.make(edit, new_names(index)));
    }

    let mut waiting = mine.to_vec();
    // What each edit of mine has gone past, in the places before it.
    let mut passed_by = vec![Vec::new(); mine.len()];
    let (mut is_dropped, mut sorted_along, mut fault) = (false, None, None);
    let mut lines = Named::new();
    for (number, edit) in theirs.iter().enumerate() {
        theirs_first
            .make_confirmed(std::slice::from_ref(edit))
            .unwrap();
        lines.make(std::slice::from_ref(edit), new_names(100 + number));

        let mut earlier = vec![edit.clone()];
        for (index, waits) in waiting.iter_mut().enumerate() {
            let formulas = ObjectFormulas {
                tabs: &theirs_first.tabs,
            };
            passed_by[index].push(earlier.clone());
            let passed = PassedEdit::new(waits, earlier, &formulas).unwrap();
            is_dropped |= passed.left.is_empty() && waits.iter().any(is_cut_or_sort);
            let has_more = sorted_column_count(&passed.left) > sorted_column_count(waits);
            if has_more && sorted_along.is_none() {
                let sort = &passed.left[0];
                let named = sorted_from_the_start(&mine[index], sort, &passed_by[index], &formulas);
                sorted_along = named.map(|edit| SortedAlong { index, edit });
            }
            *waits = passed.left;
            earlier = passed.earlier;
        }
        if !is_dropped {
            mine_first.make_confirmed(&earlier).unwrap();
        }
    }

    for (index, (edit, meaning)) in waiting.iter().zip(&meanings).enumerate() {
        let before = lines.clone();
        let left = lines.make(edit, new_names(index));
        if !mine[index].is_empty() {
            let checked = meaning.check(&left, !edit.is_empty(), &before);
            let described = |what| format!("edit {index}: {what}, {meaning:?} became {left:?}");
            fault = fault.or_else(|| checked.err().map(described));
        }
        theirs_first.make_confirmed(edit).unwrap();
    }

    BothWays {
        fault,
        theirs_first: everything(&theirs_first),
        mine_first: everything(&mine_first),
        is_dropped,
        sorted_along,
    }
}

fn new_names(edit: usize) -> u32 {
    1_000 * u32::try_from(edit + 1).unwrap()
}

fn first_difference(both: &BothWays) -> Option<String> {
    let (is, expected) = (&both.theirs_first, &both.mine_first);
    let cells = is.iter().zip(expected).find(|(left, right)| left != right);
    cells
        .map(|pair| format!("{pair:?}"))
        .or_else(|| (is.len() != expected.len()).then(|| "another number of cells".to_owned()))
}

#[test]
fn others_edits_that_arrive_one_by_one_leave_mine_what_they_mean() {
    const RELATIVE: [&str; 3] = ["=A3", "=Other!B4", "=Data!A3"];
    const ABSOLUTE: [&str; 3] = ["=$A$3", "=Other!$B$4", "=Data!$A$3"];
    let (mut dropped_count, mut sorted_along_count, mut relative_count) = (0, 0, 0);
    for seed in 1..=STORIES {
        let Story {
            text,
            theirs,
            mut mine,
        } = story(seed);

        let mut both = made_both_ways(&theirs, &mine, RELATIVE);
        while let Some(SortedAlong { index, edit }) = both.sorted_along {
            sorted_along_count += 1;
            mine[index] = edit;
            both = made_both_ways(&theirs, &mine, RELATIVE);
        }
        assert_eq!(both.fault, None, "{text}");
        if both.is_dropped {
            dropped_count += 1;
            continue;
        }

        if let Some(cells) = first_difference(&both) {
            // A sort counts the rows of a relative reference from the formula's new row, so
            // it matters whether others' rows are in between already. It leaves absolute
            // ones alone.
            relative_count += 1;
            let absolute = made_both_ways(&theirs, &mine, ABSOLUTE);
            assert_eq!(first_difference(&absolute), None, "{cells}\n{text}");
        }
    }
    assert!(dropped_count > 50, "{dropped_count}");
    assert!(sorted_along_count > 0, "{sorted_along_count}");
    assert!(relative_count * 100 < STORIES, "{relative_count}");
}
