//! The steps as bytes, to move them to a new copy of this same module. Nothing
//! saves them, so the layout can change with every build.

use std::rc::Rc;

use sheetwrite_base::number::number_conversion::u32_from_usize;
use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Row;

use super::others_cells::{AreasOnSheet, OthersCells, SortedAreas};
use super::{
    ActionId, Direction, NewStep, Phase, Step, StepId, StepLimits, StepPart, StepState, UndoSteps,
};
use crate::document::ids::SheetId;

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
        self.others_cells.0.write(out);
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
            others_cells: OthersCells(Moved::read(input)?),
            is_others_after: Moved::read(input)?,
        })
    }
}

impl Moved for AreasOnSheet {
    fn write(&self, out: &mut Output) {
        let (sheet, areas) = self;
        sheet.write(out);
        areas.0.write(out);
    }

    fn read(input: &mut Input<'_>) -> Option<Self> {
        Some((Moved::read(input)?, SortedAreas(Moved::read(input)?)))
    }
}

impl Moved for StepPart {
    fn write(&self, out: &mut Output) {
        self.action.write(out);
        u32_from_usize(self.byte_length).write(out);
    }

    fn read(input: &mut Input<'_>) -> Option<Self> {
        Some(Self {
            action: Moved::read(input)?,
            byte_length: usize_from_u32(u32::read(input)?),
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
