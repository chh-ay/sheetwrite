use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::shift::LineShift;

/// Someone who changed cells. The caller gives out the numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Writer(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Write {
    area: Area,
    writer: Writer,
}

impl Write {
    /// Becomes the writer of its cells that have none yet, and returns how many those
    /// are. The cells come row by row.
    fn claim(&self, cells: &[CellPos], writers: &mut [Option<Writer>]) -> usize {
        let (top, bottom) = (self.area.first().row, self.area.last().row);
        let start = cells.partition_point(|cell| cell.row < top);
        let end = cells.partition_point(|cell| cell.row <= bottom);

        let mut claimed = 0;
        for (cell, writer) in cells[start..end].iter().zip(&mut writers[start..end]) {
            if writer.is_none() && self.area.contains(*cell) {
                *writer = Some(self.writer);
                claimed += 1;
            }
        }

        claimed
    }
}

/// Who wrote which cells of one sheet, in the order of the writes. The areas move
/// with their cells, so a write belongs to the cells and not to their row number.
#[derive(Debug, Default)]
pub(crate) struct Writes(Vec<Write>);

impl Writes {
    pub(crate) fn add(&mut self, area: Area, writer: Writer) {
        let write = Write { area, writer };
        if self.0.last() != Some(&write) {
            self.0.push(write);
        }
    }

    pub(crate) fn apply(&mut self, shift: LineShift) {
        let mut moved: Vec<Write> = Vec::with_capacity(self.0.len());
        for Write { area, writer } in self.0.drain(..) {
            let start = moved.len();
            for (_, landed) in shift.split(area) {
                // Without this, each delete inside a write would leave one more part.
                let above = moved.get_mut(start..).and_then(<[Write]>::last_mut);
                match above.and_then(|write| Some((joined(write.area, landed, shift)?, write))) {
                    Some((area, write)) => write.area = area,
                    None => moved.push(Write {
                        area: landed,
                        writer,
                    }),
                }
            }
        }

        self.0 = moved;
    }

    /// The last writer of each cell. The cells come row by row, so one pass over the
    /// writes, the newest first, serves all of them: the log can be long.
    pub(crate) fn last_writers(&self, cells: &[CellPos]) -> Vec<Option<Writer>> {
        let mut writers = vec![None; cells.len()];
        let mut missing = cells.len();

        for write in self.0.iter().rev() {
            if missing == 0 {
                break;
            }

            missing -= write.claim(cells, &mut writers);
        }

        writers
    }

    /// Everyone who wrote the cell, in the order of their first write.
    pub(crate) fn writers_of(&self, cell: CellPos) -> Vec<Writer> {
        let mut writers = Vec::new();
        for write in &self.0 {
            if write.area.contains(cell) && !writers.contains(&write.writer) {
                writers.push(write.writer);
            }
        }

        writers
    }
}

/// One area for two parts of a write when `next` starts right after `last`.
fn joined(last: Area, next: Area, shift: LineShift) -> Option<Area> {
    let (above, below) = (last.lines(shift.axis()), next.lines(shift.axis()));

    (above.last() + 1 == below.first()).then(|| Area::new(last.first(), next.last()))
}
