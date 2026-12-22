use sheetwrite_base::{Area, Axis, CellPos, Col, Lines, Row};

use crate::cell_reference::CellReference;
use crate::change::SheetArea;
use crate::finite_number::FiniteNumber;
use crate::ids::{ObjectId, ObjectScope};
use crate::line_width::LineWidth;
use crate::moved_cells::{AfterMove, FollowsCells, MoveRefusal, MovedCells, WithoutMissingSheets};
use crate::record::{choice, record, write_list, Fields, Input, ObjectWriter, Record};
use crate::sorted_positions::sorted_positions;
use crate::style::Color;
use crate::tabs::Tabs;

record! {
    /// The small chart in one cell.
    Sparkline {
        cell: CellPos = "cell",
        source: CellReference = "source",
    }
}

/// At least one, in the order of their cells. A cell has one at most.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sparklines(Vec<Sparkline>);

impl Sparklines {
    /// As many as a column has cells.
    pub const COUNT_MAX: usize = 1_048_576;

    #[must_use]
    pub fn new(sparklines: Vec<Sparkline>) -> Option<Self> {
        if !(1..=Self::COUNT_MAX).contains(&sparklines.len()) {
            return None;
        }

        if are_in_order(&sparklines) {
            return Some(Self(sparklines));
        }

        let cell_of = |position: usize| sparklines.get(position).map(|one| one.cell);
        let by_cell = sorted_positions(sparklines.len(), &|one, other| {
            cell_of(one).cmp(&cell_of(other))
        });
        let in_order: Vec<_> = by_cell
            .into_iter()
            .filter_map(|position| sparklines.get(position).cloned())
            .collect();

        are_in_order(&in_order).then_some(Self(in_order))
    }

    #[must_use]
    pub fn as_slice(&self) -> &[Sparkline] {
        &self.0
    }
}

fn are_in_order(sparklines: &[Sparkline]) -> bool {
    sparklines.is_sorted_by(|one, next| one.cell < next.cell)
}

impl Record for Sparklines {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let sparklines = input.list(Self::COUNT_MAX);
        input.checked(Self::new(sparklines), || Self(Vec::new()))
    }

    fn write(&self, out: &mut String) {
        write_list(out, &self.0);
    }
}

choice! {
    SparklineType {
        Line = "line",
        Column = "column",
        WinLoss = "winLoss",
    }
}

choice! {
    /// What a line does at an empty cell.
    EmptyCells {
        Gap = "gap",
        Zero = "zero",
        Connect = "connect",
    }
}

/// An end of the vertical axis. Without one, each sparkline has its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxisEnd {
    SameForAll,
    Fixed(FiniteNumber),
}

impl Record for AxisEnd {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["sameForAll", "fixed"]);
        let is_same_for_all: bool = fields.field("sameForAll");
        let fixed: Option<FiniteNumber> = fields.field("fixed");

        let end = match (is_same_for_all, fixed) {
            (true, None) => Some(Self::SameForAll),
            (false, Some(number)) => Some(Self::Fixed(number)),
            _ => None,
        };

        input.checked(end, || Self::SameForAll)
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        match self {
            Self::SameForAll => object.field("sameForAll", &true),
            Self::Fixed(number) => object.field("fixed", number),
        }

        object.close();
    }
}

record! {
    /// A point is marked when it has a colour here.
    SparklineColors {
        series: Option<Color> = "series",
        axis: Option<Color> = "axis",
        markers: Option<Color> = "markers",
        negative: Option<Color> = "negative",
        first: Option<Color> = "first",
        last: Option<Color> = "last",
        high: Option<Color> = "high",
        low: Option<Color> = "low",
    }
}

record! {
    /// Sparklines that share their settings.
    SparklineGroup {
        id: ObjectId = "id",
        sparklines: Sparklines = "sparklines",
        sparkline_type: SparklineType = "sparklineType",
        colors: SparklineColors = "colors",
        /// 0.75 points without it.
        line_width: Option<LineWidth> = "lineWidthInPoints",
        empty_cells: Option<EmptyCells> = "emptyCells",
        minimum: Option<AxisEnd> = "minimum",
        maximum: Option<AxisEnd> = "maximum",
        /// The dates that place the points along the horizontal axis.
        dates: Option<CellReference> = "dates",
        is_axis_shown: bool = "showAxis",
        reads_hidden_cells: bool = "readHiddenCells",
        is_right_to_left: bool = "rightToLeft",
    }
}

impl SparklineGroup {
    fn with(&self, sparklines: Vec<Sparkline>, dates: Option<&CellReference>) -> Option<Self> {
        Some(Self {
            sparklines: Sparklines::new(sparklines)?,
            dates: dates.cloned(),
            ..self.clone()
        })
    }
}

impl FollowsCells for SparklineGroup {
    fn without_missing_sheets(&self, tabs: &Tabs) -> WithoutMissingSheets<Self> {
        let sparklines = self.sparklines.0.iter().map(|sparkline| Sparkline {
            cell: sparkline.cell,
            source: sparkline.source.without_missing_sheets(tabs),
        });
        let dates = self.dates.as_ref();
        let left = Self {
            sparklines: Sparklines(sparklines.collect()),
            dates: dates.map(|reference| reference.without_missing_sheets(tabs)),
            ..self.clone()
        };

        if left == *self {
            WithoutMissingSheets::Same
        } else {
            WithoutMissingSheets::Changed(left)
        }
    }

    fn after_move(&self, scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        // Excel leaves sparklines where they are, unlike notes.
        if moved.is_sort() {
            return AfterMove::Same;
        }

        let (mut here, mut on_target) = (Vec::new(), Vec::new());

        for sparkline in &self.sparklines.0 {
            let source = sparkline.source.after_move(moved);
            let at = |area: Area| Sparkline {
                cell: area.first(),
                source: source.clone(),
            };

            let cell = Area::new(sparkline.cell, sparkline.cell);
            match moved.follow_whole(scope, cell) {
                AfterMove::Same => here.push(at(cell)),
                AfterMove::Changed {
                    on_own_sheet,
                    on_target_sheet,
                } => {
                    here.extend(on_own_sheet.map(at));
                    on_target.extend(on_target_sheet.map(at));
                }
                AfterMove::Refused(refusal) => return AfterMove::Refused(refusal),
            }
        }

        if let Some(inserted) = moved.inserted_lines(scope) {
            fill(&mut here, inserted);
        }

        if here.len() > Sparklines::COUNT_MAX {
            return AfterMove::Refused(MoveRefusal::TooManyAreas);
        }

        let dates = self.dates.as_ref().map(|dates| dates.after_move(moved));
        let on_own_sheet = self.with(here, dates.as_ref());
        if on_own_sheet.as_ref() == Some(self) && on_target.is_empty() {
            return AfterMove::Same;
        }

        AfterMove::Changed {
            on_own_sheet,
            on_target_sheet: self.with(on_target, dates.as_ref()),
        }
    }

    fn joined_with(&self, part: &Self) -> Option<Self> {
        let both = [&self.sparklines, &part.sparklines].map(|sparklines| sparklines.0.clone());
        let has_same_settings = Self {
            sparklines: part.sparklines.clone(),
            ..self.clone()
        } == *part;

        has_same_settings
            .then(|| self.with(both.concat(), self.dates.as_ref()))
            .flatten()
    }
}

/// Lines inserted inside a group get sparklines, filled down or to the right
/// from the one before them. Lines inserted at its start get none. `sparklines`
/// are in the order of their cells, which an insertion doesn't change.
fn fill(sparklines: &mut Vec<Sparkline>, inserted: Lines) {
    let axis = inserted.axis();
    let Some(before) = inserted.first().checked_sub(1) else {
        return;
    };

    let mut filled = Vec::new();
    for Sparkline { cell, source } in sparklines.iter() {
        let is_before = Area::new(*cell, *cell).lines(axis).first() == before;
        let is_inside = is_before
            && moved_by(*cell, axis, inserted.count() + 1).is_some_and(|after| {
                sparklines
                    .binary_search_by_key(&after, |sparkline| sparkline.cell)
                    .is_ok()
            });
        if !is_inside {
            continue;
        }

        filled.extend((1..=inserted.count()).filter_map(|distance| {
            Some(Sparkline {
                cell: moved_by(*cell, axis, distance)?,
                source: source.moved_by(axis, distance),
            })
        }));
    }

    sparklines.append(&mut filled);
}

fn moved_by(cell: CellPos, axis: Axis, distance: u32) -> Option<CellPos> {
    Some(match axis {
        Axis::Row => CellPos {
            row: Row::new(cell.row.index() + distance)?,
            ..cell
        },
        Axis::Column => CellPos {
            col: Col::new(cell.col.index() + distance)?,
            ..cell
        },
    })
}

impl CellReference {
    /// As a fill does it: an area that would leave the sheet is `None`.
    fn moved_by(&self, axis: Axis, distance: u32) -> Self {
        self.with_each_area(|reference| {
            let first = moved_by(reference.area.first(), axis, distance)?;
            let last = moved_by(reference.area.last(), axis, distance)?;

            Some(SheetArea {
                sheet_id: reference.sheet_id.clone(),
                area: Area::new(first, last),
            })
        })
    }
}

#[cfg(test)]
mod tests;
