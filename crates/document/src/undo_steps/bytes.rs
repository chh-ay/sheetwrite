//! The steps as bytes, to move them to a new copy of this same module. Nothing
//! saves them, so the layout can change with every build.

use std::rc::Rc;

use rustc_hash::FxHashMap;
use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{Area, Axis, CellPos, Col, LineMove, LineShift, Lines, Row};

use super::kept_cells::{FormulaFollow, KeptCells, KeptContent, KeptPiece, WrittenAs};
use super::{
    ActionId, Direction, NewStep, OthersCells, Phase, Step, StepId, StepLimits, StepPart,
    StepState, UndoSteps,
};
use crate::cell_block::{BlockSize, CellBlock, CellOffset};
use crate::ids::SheetId;
use crate::style_runs::{StyleRun, StyleRuns};

#[derive(Default)]
struct Output(Vec<u8>);

/// Reads what [`Output`] wrote. `None` when the bytes end or hold something else.
struct Input<'b>(&'b [u8]);

trait Moved: Sized {
    fn write(&self, out: &mut Output);
    fn read(input: &mut Input<'_>) -> Option<Self>;
}

impl UndoSteps {
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Output::default();
        self.done.write(&mut out);
        self.undone.write(&mut out);
        self.phase.write(&mut out);
        self.next_id.write(&mut out);
        self.dropped.write(&mut out);

        out.0
    }

    /// `None` when the bytes don't come from [`Self::to_bytes`] of this build.
    #[must_use]
    pub fn from_bytes(bytes: &[u8], limits: StepLimits) -> Option<Self> {
        let mut input = Input(bytes);
        let steps = Self {
            limits,
            done: Moved::read(&mut input)?,
            undone: Moved::read(&mut input)?,
            phase: Moved::read(&mut input)?,
            next_id: Moved::read(&mut input)?,
            dropped: Moved::read(&mut input)?,
        };

        input.0.is_empty().then_some(steps)
    }
}

impl Input<'_> {
    fn bytes(&mut self) -> Option<&[u8]> {
        let length = usize_from_u32(u32::read(self)?);
        let (bytes, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(bytes)
    }
}

impl Output {
    fn bytes(&mut self, bytes: &[u8]) {
        u32_from_usize(bytes.len()).write(self);
        self.0.extend_from_slice(bytes);
    }
}

impl Moved for u32 {
    fn write(&self, out: &mut Output) {
        out.0.extend_from_slice(&self.to_le_bytes());
    }

    fn read(input: &mut Input<'_>) -> Option<Self> {
        let (first, rest) = input.0.split_first_chunk()?;
        let number = Self::from_le_bytes(*first);
        input.0 = rest;
        Some(number)
    }
}

impl Moved for bool {
    fn write(&self, out: &mut Output) {
        u32::from(*self).write(out);
    }

    fn read(input: &mut Input<'_>) -> Option<Self> {
        match u32::read(input)? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}

impl Moved for Rc<str> {
    fn write(&self, out: &mut Output) {
        out.bytes(self.as_bytes());
    }

    fn read(input: &mut Input<'_>) -> Option<Self> {
        std::str::from_utf8(input.bytes()?).ok().map(Self::from)
    }
}

impl<T: Moved> Moved for Vec<T> {
    fn write(&self, out: &mut Output) {
        u32_from_usize(self.len()).write(out);
        for entry in self {
            entry.write(out);
        }
    }

    fn read(input: &mut Input<'_>) -> Option<Self> {
        let count = u32::read(input)?;
        (0..count).map(|_| T::read(input)).collect()
    }
}

impl<T: Moved> Moved for Option<T> {
    fn write(&self, out: &mut Output) {
        self.is_some().write(out);
        if let Some(value) = self {
            value.write(out);
        }
    }

    fn read(input: &mut Input<'_>) -> Option<Self> {
        if bool::read(input)? {
            T::read(input).map(Some)
        } else {
            Some(None)
        }
    }
}

impl Moved for Phase {
    fn write(&self, out: &mut Output) {
        let number = match self {
            Self::Closed => 0_u32,
            Self::Open => 1,
            Self::Applying(Direction::Undo) => 2,
            Self::Applying(Direction::Redo) => 3,
        };
        number.write(out);
    }

    fn read(input: &mut Input<'_>) -> Option<Self> {
        match u32::read(input)? {
            0 => Some(Self::Closed),
            1 => Some(Self::Open),
            2 => Some(Self::Applying(Direction::Undo)),
            3 => Some(Self::Applying(Direction::Redo)),
            _ => None,
        }
    }
}

impl Moved for ActionId {
    fn write(&self, out: &mut Output) {
        self.0.write(out);
    }

    fn read(input: &mut Input<'_>) -> Option<Self> {
        u32::read(input).map(Self)
    }
}

impl Moved for SheetId {
    fn write(&self, out: &mut Output) {
        out.bytes(self.as_str().as_bytes());
    }

    fn read(input: &mut Input<'_>) -> Option<Self> {
        Self::new(std::str::from_utf8(input.bytes()?).ok()?)
    }
}

impl Moved for Step {
    fn write(&self, out: &mut Output) {
        self.id.0.write(out);
        self.work.name.write(out);
        self.work.undo.write(out);
        self.work.redo.write(out);
        self.work.moves_cells.write(out);
        // The outer level is empty for a step that is given up.
        let refusal = match &self.state {
            StepState::CanApply { refusal } => Some(refusal.as_deref().map(Rc::<str>::from)),
            StepState::GivenUp => None,
        };
        refusal.write(out);
        self.is_shortened.write(out);

        u32_from_usize(self.others_cells.len()).write(out);
        for (sheet, areas) in &self.others_cells {
            sheet.write(out);
            areas.iter().copied().collect::<Vec<_>>().write(out);
        }

        self.is_others_after.write(out);
    }

    fn read(input: &mut Input<'_>) -> Option<Self> {
        Some(Self {
            id: StepId(u32::read(input)?),
            work: NewStep {
                name: Moved::read(input)?,
                undo: Moved::read(input)?,
                redo: Moved::read(input)?,
                moves_cells: Moved::read(input)?,
            },
            state: match Option::<Option<Rc<str>>>::read(input)? {
                Some(refusal) => StepState::CanApply {
                    refusal: refusal.map(|reason| reason.to_string()),
                },
                None => StepState::GivenUp,
            },
            is_shortened: Moved::read(input)?,
            others_cells: read_others_cells(input)?,
            is_others_after: Moved::read(input)?,
        })
    }
}

fn read_others_cells(input: &mut Input<'_>) -> Option<OthersCells> {
    let mut others_cells = FxHashMap::default();
    for _ in 0..u32::read(input)? {
        let sheet = SheetId::read(input)?;
        others_cells.insert(sheet, Vec::<Area>::read(input)?.into_iter().collect());
    }
    Some(others_cells)
}

impl Moved for StepPart {
    fn write(&self, out: &mut Output) {
        match self {
            Self::Cells(cells) => {
                true.write(out);
                cells.write(out);
            }
            Self::Elsewhere {
                action,
                byte_length,
            } => {
                false.write(out);
                action.write(out);
                u32_from_usize(*byte_length).write(out);
            }
        }
    }

    fn read(input: &mut Input<'_>) -> Option<Self> {
        if bool::read(input)? {
            return KeptCells::read(input).map(Self::Cells);
        }

        Some(Self::Elsewhere {
            action: Moved::read(input)?,
            byte_length: usize_from_u32(u32::read(input)?),
        })
    }
}

impl Moved for KeptCells {
    fn write(&self, out: &mut Output) {
        self.sheet.write(out);
        match &self.content {
            KeptContent::Block(block) => {
                true.write(out);
                out.bytes(&block.to_bytes());
            }
            KeptContent::Styles(styles) => {
                false.write(out);
                styles.area().write(out);
                styles.runs().to_vec().write(out);
            }
        }
        (self.written_as == WrittenAs::Range).write(out);
        self.pieces.write(out);
        self.follows.write(out);
    }

    fn read(input: &mut Input<'_>) -> Option<Self> {
        Some(Self {
            sheet: Moved::read(input)?,
            content: if bool::read(input)? {
                let block = CellBlock::from_bytes(input.bytes()?, BlockSize::CELLS_MAX);
                KeptContent::Block(Rc::new(block.ok()?))
            } else {
                let area = Area::read(input)?;
                KeptContent::Styles(Rc::new(StyleRuns::from_runs(area, Moved::read(input)?)?))
            },
            written_as: if bool::read(input)? {
                WrittenAs::Range
            } else {
                WrittenAs::SingleCells
            },
            pieces: Moved::read(input)?,
            follows: Moved::read(input)?,
        })
    }
}

impl Moved for StyleRun {
    fn write(&self, out: &mut Output) {
        // A sheet has fewer than 2^35 cells, so a run can need more than 32 bits.
        out.bytes(&self.cell_count.to_le_bytes());
        self.style.write(out);
    }

    fn read(input: &mut Input<'_>) -> Option<Self> {
        Some(Self {
            cell_count: u64::from_le_bytes(input.bytes()?.try_into().ok()?),
            style: Moved::read(input)?,
        })
    }
}

impl Moved for KeptPiece {
    fn write(&self, out: &mut Output) {
        self.offset.row.write(out);
        self.offset.column.write(out);
        self.area.write(out);
    }

    fn read(input: &mut Input<'_>) -> Option<Self> {
        Some(Self {
            offset: CellOffset {
                row: Moved::read(input)?,
                column: Moved::read(input)?,
            },
            area: Moved::read(input)?,
        })
    }
}

impl Moved for Area {
    fn write(&self, out: &mut Output) {
        for corner in [self.first(), self.last()] {
            corner.row.index().write(out);
            corner.col.index().write(out);
        }
    }

    fn read(input: &mut Input<'_>) -> Option<Self> {
        let mut corner = || {
            Some(CellPos {
                row: Row::new(u32::read(input)?)?,
                col: Col::new(u32::read(input)?)?,
            })
        };
        Some(Self::new(corner()?, corner()?))
    }
}

impl Moved for FormulaFollow {
    fn write(&self, out: &mut Output) {
        match self {
            Self::Lines {
                sheet,
                sheet_name,
                edits,
            } => {
                true.write(out);
                sheet.write(out);
                sheet_name.write(out);
                edits.write(out);
            }
            Self::Renamed { from, to } => {
                false.write(out);
                from.write(out);
                to.write(out);
            }
        }
    }

    fn read(input: &mut Input<'_>) -> Option<Self> {
        Some(if bool::read(input)? {
            Self::Lines {
                sheet: Moved::read(input)?,
                sheet_name: Moved::read(input)?,
                edits: Moved::read(input)?,
            }
        } else {
            Self::Renamed {
                from: Moved::read(input)?,
                to: Moved::read(input)?,
            }
        })
    }
}

impl Moved for LineShift {
    fn write(&self, out: &mut Output) {
        let (kind, lines, landing) = match *self {
            Self::Insert(lines) => (0_u32, lines, 0),
            Self::Remove(lines) => (1, lines, 0),
            Self::Move(moved) => (2, moved.from(), moved.landing().first()),
        };
        kind.write(out);
        (lines.axis() == Axis::Row).write(out);
        lines.first().write(out);
        lines.count().write(out);
        landing.write(out);
    }

    fn read(input: &mut Input<'_>) -> Option<Self> {
        let kind = u32::read(input)?;
        let axis = if bool::read(input)? {
            Axis::Row
        } else {
            Axis::Column
        };
        let lines = Lines::new(axis, u32::read(input)?, u32::read(input)?)?;
        let landing = u32::read(input)?;
        match kind {
            0 => Some(Self::Insert(lines)),
            1 => Some(Self::Remove(lines)),
            2 => LineMove::new(lines, landing).map(Self::Move),
            _ => None,
        }
    }
}
