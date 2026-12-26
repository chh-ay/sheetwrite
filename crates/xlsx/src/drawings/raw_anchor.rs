//! The place of a frame, from its XML to the document's form.

use sheetwrite_base::{Axis, CellPos, Col, Row};
use sheetwrite_document::{Anchor, AnchorAtCell, AnchorAtPosition, Corner, Emu, Size, Span};

use super::read::LinePlaces;
use crate::error::Result;
use crate::number::parse_number;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

/// Column and row, each with the distance into it.
type RawCorner = [Option<u64>; 4];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum AnchorKind {
    #[default]
    Span,
    Cell,
    Fixed,
}

/// As far as the file gives it. What is missing is `None`.
#[derive(Default)]
pub(super) struct RawAnchor {
    kind: AnchorKind,
    pub(super) from: RawCorner,
    pub(super) to: RawCorner,
    pub(super) position: [Option<u64>; 2],
    pub(super) size: [Option<u64>; 2],
}

impl RawAnchor {
    /// `None` for an element that is no anchor.
    pub(super) fn open(tag: StartTag<'_>) -> Option<Self> {
        let kind = match tag.local_name() {
            b"twoCellAnchor" => match tag.attribute(b"editAs").map(|mode| mode.bytes()) {
                Some(b"oneCell") => AnchorKind::Cell,
                Some(b"absolute") => AnchorKind::Fixed,
                Some(_) | None => AnchorKind::Span,
            },
            b"oneCellAnchor" => AnchorKind::Cell,
            b"absoluteAnchor" => AnchorKind::Fixed,
            _ => return None,
        };
        Some(Self {
            kind,
            ..Self::default()
        })
    }

    /// `None` when a number is missing.
    pub(super) fn settle(&self, lines: &dyn LinePlaces) -> Option<Anchor> {
        if let Some([from_left, from_top]) = both(self.position) {
            return Some(Anchor::Fixed(AnchorAtPosition {
                from_left,
                from_top,
                size: size_of(both(self.size)?),
            }));
        }

        let from = corner(self.from)?;
        if let Some(size) = both(self.size) {
            return Some(Anchor::Cell(AnchorAtCell {
                corner: from,
                size: size_of(size),
            }));
        }

        let to = corner(self.to)?;
        if self.kind == AnchorKind::Span {
            // Some programs swap the corners of a line that goes up.
            let is_ordered = from.cell.row <= to.cell.row && from.cell.col <= to.cell.col;
            let end = if is_ordered { to } else { from.clone() };
            let span = Span::new(from.clone(), end).or_else(|| Span::new(from.clone(), from));
            return span.map(Anchor::Span);
        }

        // The file has both corners, but the object keeps its size.
        let [start, end] = [&from, &to].map(|at| distance_to(at, lines));
        let length = |side: usize| Emu::new(end[side].saturating_sub(start[side]));
        let size = size_of([length(0)?, length(1)?]);
        Some(if self.kind == AnchorKind::Cell {
            Anchor::Cell(AnchorAtCell { corner: from, size })
        } else {
            Anchor::Fixed(AnchorAtPosition {
                from_left: Emu::new(start[0])?,
                from_top: Emu::new(start[1])?,
                size,
            })
        })
    }
}

/// From the left and the upper edge of the sheet.
fn distance_to(corner: &Corner, lines: &dyn LinePlaces) -> [u64; 2] {
    let left = lines.start_of(Axis::Column, corner.cell.col.index());
    let top = lines.start_of(Axis::Row, corner.cell.row.index());
    [left + corner.x_offset.get(), top + corner.y_offset.get()]
}

fn both([first, second]: [Option<u64>; 2]) -> Option<[Emu; 2]> {
    Some([Emu::new(first?)?, Emu::new(second?)?])
}

const fn size_of([width, height]: [Emu; 2]) -> Size {
    Size { width, height }
}

/// A place past the end of the sheet counts as its last line.
fn corner([column, x_offset, row, y_offset]: RawCorner) -> Option<Corner> {
    let line = |axis: Axis, written: u64| {
        let last = axis.length() - 1;
        u32::try_from(written).map_or(last, |known| known.min(last))
    };
    Some(Corner {
        cell: CellPos {
            row: Row::new(line(Axis::Row, row?))?,
            col: Col::new(line(Axis::Column, column?))?,
        },
        x_offset: Emu::new(x_offset.unwrap_or(0))?,
        y_offset: Emu::new(y_offset.unwrap_or(0))?,
    })
}

/// An object can lie a little outside of the sheet, where no cell is. It then starts at its edge.
fn coordinate(written: &[u8]) -> Option<u64> {
    let number = parse_number(written)?;
    if number <= 0.0 {
        return Some(0);
    }

    let digits = format!("{number:.0}");
    digits.parse().ok().filter(|length| *length <= Emu::MAX)
}

pub(super) fn lengths(tag: StartTag<'_>, names: [&[u8]; 2]) -> [Option<u64>; 2] {
    names.map(|name| tag.attribute(name).and_then(|at| coordinate(at.bytes())))
}

/// Reads up to the end of `xdr:from` or `xdr:to`.
pub(super) fn read_corner(reader: &mut XmlReader<&[u8]>) -> Result<RawCorner> {
    const NAMES: [&[u8]; 4] = [b"col", b"colOff", b"row", b"rowOff"];

    let mut corner = RawCorner::default();
    let mut open = None;
    loop {
        match reader.next_token()? {
            Token::Start(tag) => {
                open = NAMES.iter().position(|name| *name == tag.local_name());
                if open.is_none() {
                    reader.skip_element()?;
                }
            }
            Token::Text(text) => {
                if let Some(place) = open {
                    corner[place] = coordinate(text.bytes());
                }
            }
            // The end of a number, or of the corner itself.
            Token::End if open.take().is_some() => {}
            Token::End | Token::Finish => return Ok(corner),
        }
    }
}
