//! Saved plans cross the host seam as typed lanes: `u32` codes, `f64` literals and a string table.
//!
//! The first code is the step count. Each step is a step code and its operands, in the order
//! below. A string operand is an index into the string table; a number literal is an index into
//! the literal lane. Every count is checked against the remaining codes before allocation, and
//! every code must be consumed, so a truncated or padded plan is a definition failure.

use crate::buffers::row_index;
use crate::plan::{
    Aggregate, AggregateOp, CompareOp, Diagnostic, ErrorPolicy, JoinKind, Limits, Literal,
    OutputColumn, Plan, Predicate, Step, StringPairs, MAX_PREDICATE_DEPTH,
};
use crate::wire::{decode_strings, decode_type};

mod writer;
pub(crate) use writer::PlanWriter;

/// Code and literal lanes above this length are rejected before decoding; saved plans and
/// query lists are small.
const MAX_PLAN_CODES: usize = 256 * 1024;

/// Step codes. `filter`: predicate. `select`: count, ids. `rename`: count, id/name pairs.
/// `changeType`: id, type, policy. `join`: input, kind, count, left/right pairs. `group`: count,
/// ids, count, aggregates as id, name, op, column or `NO_COLUMN`. `unpivot`: count, ids,
/// attribute id/name, value id/name.
const STEP_FILTER: u32 = 1;
const STEP_SELECT: u32 = 2;
const STEP_RENAME: u32 = 3;
const STEP_CHANGE_TYPE: u32 = 4;
const STEP_JOIN: u32 = 5;
const STEP_GROUP: u32 = 6;
const STEP_UNPIVOT: u32 = 7;

/// Predicate codes. `compare`: column, op, literal. `isNull` and `isTrue`: column. `contains`:
/// column, text. `and`/`or`: count, predicates. `not`: predicate.
const PREDICATE_COMPARE: u32 = 1;
const PREDICATE_IS_NULL: u32 = 2;
const PREDICATE_IS_TRUE: u32 = 3;
const PREDICATE_CONTAINS: u32 = 4;
const PREDICATE_AND: u32 = 5;
const PREDICATE_OR: u32 = 6;
const PREDICATE_NOT: u32 = 7;

/// Literal codes; `number` and `text` are followed by a lane or string-table index.
const LITERAL_NULL: u32 = 0;
const LITERAL_FALSE: u32 = 1;
const LITERAL_TRUE: u32 = 2;
const LITERAL_NUMBER: u32 = 3;
const LITERAL_TEXT: u32 = 4;

/// Marks an absent string: the source column of a row-count aggregate, or an optional string
/// in a query list.
pub(crate) const NO_COLUMN: u32 = u32::MAX;

/// Gives an enum its lane codes, both ways from one table. A variant without a code does not
/// compile, so the reader and the writer cannot disagree.
macro_rules! lane_codes {
    ($name:ident { $($variant:ident = $code:literal),+ $(,)? }) => {
        impl $name {
            const fn code(self) -> u32 {
                match self {
                    $(Self::$variant => $code),+
                }
            }

            fn from_code(code: u32) -> Result<Self, Diagnostic> {
                match code {
                    $($code => Ok(Self::$variant),)+
                    _ => Err(definition()),
                }
            }
        }
    };
}

// Operator codes start at one; zero is never valid.
lane_codes!(CompareOp {
    Eq = 1,
    Neq = 2,
    Lt = 3,
    Lte = 4,
    Gt = 5,
    Gte = 6,
});
lane_codes!(ErrorPolicy { Error = 1, Null = 2 });
lane_codes!(JoinKind {
    Inner = 1,
    Left = 2,
    Right = 3,
    Full = 4,
    LeftSemi = 5,
    RightSemi = 6,
    LeftAnti = 7,
    RightAnti = 8,
});
lane_codes!(AggregateOp {
    CountRows = 1,
    Count = 2,
    Sum = 3,
    Average = 4,
    Min = 5,
    Max = 6,
});

/// Borrowed host lanes for one plan. The decoder copies the string table once, then clones
/// each string that the plan uses.
#[derive(Debug)]
pub struct PlanWire<'a> {
    /// Step, predicate and literal codes, starting with the step count.
    pub codes: &'a [u32],
    /// Number literals, indexed by `LITERAL_NUMBER` operands.
    pub numbers: &'a [f64],
    /// UTF-8 bytes of the string table.
    pub text: &'a [u8],
    /// String table boundaries: string i is `text[offsets[i]..offsets[i + 1]]`.
    pub offsets: &'a [u32],
}

/// Reads typed lanes in order; the Power Query codec reuses it for query lists.
pub(crate) struct Cursor<'a> {
    codes: &'a [u32],
    position: usize,
    numbers: &'a [f64],
    strings: Vec<String>,
}

pub(crate) fn definition() -> Diagnostic {
    Diagnostic::new("definition")
}

impl<'a> Cursor<'a> {
    pub(crate) fn new(wire: PlanWire<'a>) -> Result<Self, Diagnostic> {
        if wire.codes.len() > MAX_PLAN_CODES || wire.numbers.len() > MAX_PLAN_CODES {
            return Err(Diagnostic::limit());
        }

        Ok(Self {
            codes: wire.codes,
            position: 0,
            numbers: wire.numbers,
            strings: decode_strings(wire.text, wire.offsets)?,
        })
    }

    /// Whether every code was read; a padded lane is a definition failure.
    pub(crate) const fn finished(&self) -> bool {
        self.position == self.codes.len()
    }

    pub(crate) fn code(&mut self) -> Result<u32, Diagnostic> {
        let code = *self.codes.get(self.position).ok_or_else(definition)?;
        self.position += 1;

        Ok(code)
    }

    /// Each counted item uses at least one code, so a larger count cannot be valid.
    pub(crate) fn count(&mut self) -> Result<usize, Diagnostic> {
        let count = row_index(self.code()?)?;
        if count > self.codes.len() - self.position {
            return Err(definition());
        }

        Ok(count)
    }

    pub(crate) fn string(&mut self) -> Result<String, Diagnostic> {
        let index = row_index(self.code()?)?;

        self.strings.get(index).cloned().ok_or_else(definition)
    }

    pub(crate) fn strings(&mut self) -> Result<Vec<String>, Diagnostic> {
        let count = self.count()?;

        (0..count).map(|_| self.string()).collect()
    }

    fn pairs(&mut self) -> Result<StringPairs, Diagnostic> {
        let count = self.count()?;

        (0..count)
            .map(|_| Ok((self.string()?, self.string()?)))
            .collect()
    }

    fn output(&mut self) -> Result<OutputColumn, Diagnostic> {
        Ok(OutputColumn {
            id: self.string()?,
            name: self.string()?,
        })
    }

    fn literal(&mut self) -> Result<Literal, Diagnostic> {
        Ok(match self.code()? {
            LITERAL_NULL => Literal::Null,
            LITERAL_FALSE => Literal::Logical(false),
            LITERAL_TRUE => Literal::Logical(true),
            LITERAL_NUMBER => {
                let number = *self
                    .numbers
                    .get(row_index(self.code()?)?)
                    .ok_or_else(definition)?;

                // A number literal must be finite, like the values of a number column.
                if !number.is_finite() {
                    return Err(definition());
                }

                Literal::Number(number)
            }
            LITERAL_TEXT => Literal::Text(self.string()?),
            _ => return Err(definition()),
        })
    }

    /// Nesting is bounded here so a hostile plan cannot exhaust the native stack.
    fn predicate(&mut self, depth: usize) -> Result<Predicate, Diagnostic> {
        if depth >= MAX_PREDICATE_DEPTH {
            return Err(Diagnostic::limit());
        }

        Ok(match self.code()? {
            PREDICATE_COMPARE => Predicate::Compare {
                column: self.string()?,
                op: CompareOp::from_code(self.code()?)?,
                value: self.literal()?,
            },
            PREDICATE_IS_NULL => Predicate::IsNull {
                column: self.string()?,
            },
            PREDICATE_IS_TRUE => Predicate::IsTrue {
                column: self.string()?,
            },
            PREDICATE_CONTAINS => Predicate::Contains {
                column: self.string()?,
                text: self.string()?,
            },
            code @ (PREDICATE_AND | PREDICATE_OR) => {
                let count = self.count()?;
                let predicates = (0..count)
                    .map(|_| self.predicate(depth + 1))
                    .collect::<Result<_, _>>()?;

                if code == PREDICATE_AND {
                    Predicate::And { predicates }
                } else {
                    Predicate::Or { predicates }
                }
            }
            PREDICATE_NOT => Predicate::Not {
                predicate: Box::new(self.predicate(depth + 1)?),
            },
            _ => return Err(definition()),
        })
    }

    fn aggregate(&mut self) -> Result<Aggregate, Diagnostic> {
        let id = self.string()?;
        let name = self.string()?;
        let op = AggregateOp::from_code(self.code()?)?;
        let column = match self.code()? {
            NO_COLUMN => None,
            index => Some(
                self.strings
                    .get(row_index(index)?)
                    .cloned()
                    .ok_or_else(definition)?,
            ),
        };

        Ok(Aggregate {
            id,
            name,
            op,
            column,
        })
    }

    pub(crate) fn step(&mut self) -> Result<Step, Diagnostic> {
        Ok(match self.code()? {
            STEP_FILTER => Step::Filter {
                predicate: self.predicate(0)?,
            },
            STEP_SELECT => Step::Select {
                columns: self.strings()?,
            },
            STEP_RENAME => Step::Rename {
                columns: self.pairs()?,
            },
            STEP_CHANGE_TYPE => Step::ChangeType {
                column: self.string()?,
                column_type: u8::try_from(self.code()?)
                    .ok()
                    .and_then(|code| decode_type(code).ok())
                    .ok_or_else(definition)?,
                on_error: ErrorPolicy::from_code(self.code()?)?,
            },
            STEP_JOIN => Step::Join {
                input: self.string()?,
                join: JoinKind::from_code(self.code()?)?,
                keys: self.pairs()?,
            },
            STEP_GROUP => {
                let keys = self.strings()?;
                let count = self.count()?;
                let aggregates = (0..count)
                    .map(|_| self.aggregate())
                    .collect::<Result<_, _>>()?;

                Step::Group { keys, aggregates }
            }
            STEP_UNPIVOT => Step::Unpivot {
                columns: self.strings()?,
                attribute: self.output()?,
                value: self.output()?,
            },
            _ => return Err(definition()),
        })
    }
}

impl Cursor<'_> {
    /// A step count, then that many steps; the count respects the execution step limit.
    pub(crate) fn steps(&mut self, limits: &Limits) -> Result<Plan, Diagnostic> {
        let count = self.count()?;
        if count > limits.max_steps {
            return Err(Diagnostic::limit());
        }

        (0..count).map(|_| self.step()).collect()
    }
}

impl Cursor<'_> {
    /// The string-table entry at an index that was already read from the code lane.
    pub(crate) fn string_at(&self, index: u32) -> Result<String, Diagnostic> {
        self.strings
            .get(row_index(index)?)
            .cloned()
            .ok_or_else(definition)
    }
}

/// Decodes a bounded saved step list; schema-dependent validation happens in execution.
pub fn decode_plan(wire: PlanWire<'_>, limits: &Limits) -> Result<Plan, Diagnostic> {
    let mut cursor = Cursor::new(wire)?;
    let plan = cursor.steps(limits)?;

    if !cursor.finished() {
        return Err(definition());
    }

    Ok(plan)
}

#[cfg(test)]
mod tests;
