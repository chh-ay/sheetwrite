//! A table stays one block with its header on top. Where Excel refuses an edit
//! that would break it up, so do we. Where a peer's document has the edit already,
//! the table goes on with the rows that stay together.

use super::MadeBy;
use sheetwrite_base::{Area, Axis, Cut, LineMove, LineShift, Lines, PartShift, Shift};

use super::{EffectOnSheet, MoveRefusal, MovedCells};
use crate::ids::ObjectScope;

/// The cells of a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TableCells {
    pub(crate) area: Area,
    pub(crate) has_header: bool,
    pub(crate) has_totals: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TableAfter {
    Gone,
    OnOwnSheet {
        cells: TableCells,
        columns: ColumnEdit,
    },
    OnTargetSheet(TableCells),
}

/// What happens to the columns of a table, which are counted from its first one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColumnEdit {
    Same,
    Inserted { at: u32, count: u32 },
    Removed { first: u32, last: u32 },
    Moved { first: u32, count: u32, to: u32 },
}

type AfterEdit = Result<Option<TableAfter>, MoveRefusal>;

impl TableCells {
    const fn rows(self) -> Lines {
        self.area.lines(Axis::Row)
    }

    /// The rows between the header and the totals; `None` when there are none.
    pub(crate) fn data_rows(self) -> Option<Lines> {
        let rows = self.rows();
        let first = rows.first() + u32::from(self.has_header);
        let end = rows.last() + 1 - u32::from(self.has_totals);

        Lines::between(Axis::Row, first, end.checked_sub(1)?)
    }

    /// Whether enough is left of it to be a table: its header, or a row for data. Only
    /// somebody else's edit takes the last row from under a header.
    pub(crate) fn are_a_table(self) -> bool {
        let fixed_rows = u32::from(self.has_header) + u32::from(self.has_totals);

        self.data_rows().is_some() || (self.has_header && self.rows().count() == fixed_rows)
    }

    /// Rows that come in right below a header that stands alone are its table's again.
    fn with_new_rows(self, new: Lines) -> Option<Self> {
        let header = self.rows();
        let stands_alone = self.data_rows().is_none() && !self.has_totals;
        if !stands_alone || new.first() != header.last() + 1 {
            return None;
        }

        Lines::between(Axis::Row, header.first(), new.last()).map(|rows| self.with_lines(rows))
    }

    const fn with_lines(self, lines: Lines) -> Self {
        Self {
            area: self.area.with_lines(lines),
            ..self
        }
    }
}

const fn on_own_sheet(cells: TableCells) -> TableAfter {
    TableAfter::OnOwnSheet {
        cells,
        columns: ColumnEdit::Same,
    }
}

impl MovedCells<'_> {
    /// `None` when the table stays as it is.
    pub(crate) fn follow_table(&self, scope: &ObjectScope, table: TableCells) -> AfterEdit {
        let after = match self.effect_in(scope) {
            None => None,
            Some(EffectOnSheet::CutAway(cut)) => cut
                .source()
                .covers(table.area)
                .then(|| cut.moved_part(table.area))
                .flatten()
                .map(|area| TableAfter::OnTargetSheet(TableCells { area, ..table })),
            Some(EffectOnSheet::Shift(Shift::Cut(cut))) if cut.source().covers(table.area) => cut
                .moved_part(table.area)
                .map(|area| on_own_sheet(TableCells { area, ..table })),
            Some(EffectOnSheet::PastedOver(cut) | EffectOnSheet::Shift(Shift::Cut(cut))) => {
                under_a_paste(cut, table)
            }
            Some(EffectOnSheet::Shift(Shift::Lines(shift))) => {
                let after = self.after_lines(shift, table);
                let gives_way = match self.made_by {
                    MadeBy::ThisPerson | MadeBy::Undo | MadeBy::TakingBack => false,
                    MadeBy::Peer => shift.axis() == Axis::Row,
                };
                if after.is_err() && gives_way {
                    Some(after_torn_rows(shift, table))
                } else {
                    after?
                }
            }
            Some(EffectOnSheet::Shift(Shift::Part(part))) => self.after_part(part, table)?,
            Some(EffectOnSheet::Sorted(places)) => {
                let sorted = places.area();
                let is_among_data = table
                    .data_rows()
                    .is_some_and(|data| data.covers(sorted.lines(Axis::Row)));
                if sorted.intersects(table.area) && !is_among_data {
                    return Err(MoveRefusal::TearsTable);
                }

                None
            }
        };

        Ok(after.filter(|changed| *changed != on_own_sheet(table)))
    }

    /// Cells inserted or deleted inside a table must be as wide as the table, or
    /// as high; beside it, they may reach past it.
    fn after_part(&self, part: PartShift, table: TableCells) -> AfterEdit {
        let across = part.across();
        let beside = table.area.lines(across.axis());
        let is_below = matches!(
            part.shift(),
            LineShift::Insert(new) if new.axis() == Axis::Row && new.first() > table.rows().last()
        );
        if !across.meets(beside) || (is_below && !across.covers(beside)) {
            return Ok(None);
        }

        let after = self.after_lines(part.shift(), table)?;
        let changes = after.is_some_and(|changed| changed != on_own_sheet(table));
        let fits = if is_inside(part.shift(), table.area) {
            across == beside
        } else {
            across.covers(beside)
        };

        if changes && !fits {
            Err(MoveRefusal::TearsTable)
        } else {
            Ok(after)
        }
    }

    fn after_lines(&self, shift: LineShift, table: TableCells) -> AfterEdit {
        let lines = table.area.lines(shift.axis());
        if let LineShift::Insert(inserted) = shift {
            let is_pushed_off = inserted.first() <= lines.last()
                && lines.last() + inserted.count() >= lines.axis().length();
            if is_pushed_off {
                return Err(MoveRefusal::TearsTable);
            }
        }

        let Some(carried) = shift.carry(lines) else {
            return Ok(Some(TableAfter::Gone));
        };
        let cells = table.with_lines(carried);

        match (shift, shift.axis()) {
            (LineShift::Insert(new), Axis::Row) => Ok(Some(on_own_sheet(
                table.with_new_rows(new).unwrap_or(cells),
            ))),
            (LineShift::Remove(removed), Axis::Row) => self.without_rows(removed, table, cells),
            (LineShift::Move(moved), Axis::Row) => {
                if stays_among_data(moved, table) {
                    return Ok(None);
                }
                let is_allowed = match self.made_by {
                    MadeBy::ThisPerson | MadeBy::Peer => false,
                    MadeBy::Undo | MadeBy::TakingBack => is_between_others(moved, table),
                };
                if moves_out_of(moved, table) && !is_allowed {
                    return Err(MoveRefusal::TearsTable);
                }

                Ok(Some(on_own_sheet(cells)))
            }
            (_, Axis::Column) => {
                let columns = column_edit(shift, lines)?;
                let area = if matches!(columns, ColumnEdit::Moved { .. }) {
                    table
                } else {
                    cells
                };

                Ok(Some(TableAfter::OnOwnSheet {
                    cells: area,
                    columns,
                }))
            }
        }
    }
}

impl MovedCells<'_> {
    fn without_rows(&self, removed: Lines, before: TableCells, after: TableCells) -> AfterEdit {
        let rows = before.rows();
        if !removed.meets(rows) {
            return Ok(Some(on_own_sheet(after)));
        }

        if before.has_header && removed.first() <= rows.first() {
            return Err(MoveRefusal::RemovesTableHeader);
        }

        // An undo takes a row away that came to a table without rows.
        let may_lose_all = before.has_header
            && match self.made_by {
                MadeBy::ThisPerson | MadeBy::Peer => false,
                MadeBy::Undo | MadeBy::TakingBack => true,
            };
        let loses_all = before.data_rows().is_some_and(|data| removed.covers(data));
        if loses_all && !may_lose_all {
            return Err(MoveRefusal::RemovesTableRows);
        }

        let loses_totals = before.has_totals && rows.last() <= removed.last();
        Ok(Some(on_own_sheet(TableCells {
            has_totals: before.has_totals && !loses_totals,
            ..after
        })))
    }
}

/// A block that covers the whole table takes its place.
fn under_a_paste(cut: Cut, table: TableCells) -> Option<TableAfter> {
    cut.target().covers(table.area).then_some(TableAfter::Gone)
}

/// Whether new lines there would have some of `around` on both sides.
const fn starts_inside(new: Lines, around: Lines) -> bool {
    let first = new.first();

    around.first() < first && first <= around.last()
}

fn is_inside(shift: LineShift, area: Area) -> bool {
    let lines = area.lines(shift.axis());
    let cuts = |taken: Lines| taken.meets(lines) && !taken.covers(lines);

    match shift {
        LineShift::Insert(inserted) => starts_inside(inserted, lines),
        LineShift::Remove(removed) => cuts(removed),
        LineShift::Move(moved) => cuts(moved.from()) || starts_inside(moved.landing(), lines),
    }
}

/// What is left of a table that rows are taken from, or that they are moved out of.
/// Two people can each delete one of its last two rows, so its header alone is enough:
/// a new row would move everything below it on one screen and not on the other.
fn after_torn_rows(shift: LineShift, table: TableCells) -> TableAfter {
    let rows = table.rows();
    let rows_left = match shift {
        LineShift::Move(moved) => LineShift::Remove(moved.from())
            .carry(rows)
            .and_then(|closed| LineShift::Insert(moved.landing()).carry(closed)),
        LineShift::Insert(_) | LineShift::Remove(_) => shift.carry(rows),
    };
    let Some(left) = rows_left else {
        return TableAfter::Gone;
    };

    let cells = TableCells {
        area: table.area.with_lines(left),
        has_header: table.has_header && shift.carry_line(rows.first()) == Some(left.first()),
        has_totals: table.has_totals && shift.carry_line(rows.last()) == Some(left.last()),
    };

    if cells.are_a_table() {
        on_own_sheet(cells)
    } else {
        TableAfter::Gone
    }
}

/// Whether rows of data only trade places. The table stays as it is then, also where a
/// range would lose the row at its edge.
fn stays_among_data(moved: LineMove, table: TableCells) -> bool {
    let holds = |data: Lines| data.covers(moved.from()) && data.covers(moved.landing());

    table.data_rows().is_some_and(holds)
}

/// The header and the totals keep their places, and data rows stay between them.
/// Rows from elsewhere may be moved in.
const fn moves_out_of(moved: LineMove, table: TableCells) -> bool {
    let (from, rows) = (moved.from(), table.rows());

    from.meets(rows) && !from.covers(rows)
}

/// Rows that were moved into the table are still between two others of it. Without its
/// first or last row, it would lose its header or reach to where that row goes.
const fn is_between_others(moved: LineMove, table: TableCells) -> bool {
    let (from, rows) = (moved.from(), table.rows());

    rows.first() < from.first() && from.last() < rows.last()
}

fn column_edit(shift: LineShift, columns: Lines) -> Result<ColumnEdit, MoveRefusal> {
    let from_first = |column: u32| column - columns.first();

    match shift {
        LineShift::Insert(inserted) => Ok(if starts_inside(inserted, columns) {
            ColumnEdit::Inserted {
                at: from_first(inserted.first()),
                count: inserted.count(),
            }
        } else {
            ColumnEdit::Same
        }),
        LineShift::Remove(removed) if removed.meets(columns) => Ok(ColumnEdit::Removed {
            first: from_first(removed.first().max(columns.first())),
            last: from_first(removed.last().min(columns.last())),
        }),
        LineShift::Remove(_) => Ok(ColumnEdit::Same),
        LineShift::Move(moved) => moved_columns(moved, columns),
    }
}

/// Excel lets rows into a table, but no columns.
fn moved_columns(moved: LineMove, columns: Lines) -> Result<ColumnEdit, MoveRefusal> {
    let (from, landing) = (moved.from(), moved.landing());
    if from.covers(columns) {
        return Ok(ColumnEdit::Same);
    }

    if columns.covers(from) && columns.covers(landing) {
        return Ok(ColumnEdit::Moved {
            first: from.first() - columns.first(),
            count: from.count(),
            to: landing.first() - columns.first(),
        });
    }

    let closed = LineShift::Remove(from).carry(columns);
    let splits = closed.is_some_and(|rest| starts_inside(landing, rest));
    if from.meets(columns) || splits {
        Err(MoveRefusal::TearsTable)
    } else {
        Ok(ColumnEdit::Same)
    }
}
