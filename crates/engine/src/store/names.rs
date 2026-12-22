//! Defined names: named ranges such as `Scale = Data!$C$1`, and names that
//! hold a formula, such as `Tax = 0.2`,
//! `Recent = OFFSET(Data!$A$1,COUNT(Data!$A:$A)-5,0,5)` or
//! `MYFN = LAMBDA(x,x+1)`.
//!
//! The store keeps one [`NameTable`] entry per name without case, holding the
//! name's definition in each scope. A formula holds the entry's id
//! ([`Ast::DefinedName`]) for each name it uses, defined yet or not, and
//! reads the definition through the table whenever it is evaluated or
//! walked: the sheet's own definition first, then the workbook's. A
//! definition change therefore rewrites no formula tree: the formulas that
//! use a changed name get their reads and flags again and recalculate
//! (`rebind_name_users`).
//!
//! As in Excel, relative references in a name's formula are relative to cell
//! A1, and a formula at C5 that uses the name reads them two columns right
//! and four rows down. Such a formula is read in place, its relative
//! references moved by the reading cell's row and column
//! ([`NameView::Shifted`]), while every moved reference stays in the sheet;
//! one that reads a table, holds a LAMBDA or would leave the sheet is placed
//! in a copy for that cell ([`NameView::Placed`]). Every other definition is
//! read as it is stored, by every formula that uses it.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rustc_hash::FxHashMap;
use wasm_bindgen::prelude::*;

pub(crate) mod shapes;
mod size;
mod uses;

use size::definition_size;
use uses::{
    follows_names, holds_lambda, is_positional, name_use, name_users_family, reference_target,
    used_names, walk, NameUse, NameUses,
};

use super::CellStore;
use crate::calc::{
    bind_defined_names, for_each_table_ref, invalidate_sheet_refs, is_external_sheet, move_refs,
    moved_span, parse, parse_name, relative_reach, rename_sheet_refs, rename_table_refs,
    resolve_structured_refs, same_name, sheet_name_key, sheet_name_needs_quotes, shift_cols,
    shift_range, shift_rows, translate_name_refs, workbook_name_key, write_sheet_name,
    ArrayLiteral, Ast, NameId, NamedRangeRef, NodeVisit, RefFlags, WrittenNames, WrittenTableRef,
    SHEET_COLS, SHEET_ROWS,
};
use crate::cell_move::{move_cell_refs, CellMove};
use crate::eval::place::{current_formula_origin, read_shifted, shifted_cell, shifted_range};
use crate::formula_rewrite::write_references;
use crate::formula_slots::{FormulaId, FormulaStore};
use crate::graph::SheetFormulas;
use crate::memory::MemoryOwnerStats;
use crate::sheet_handle::SheetHandle;
use crate::tables::{Table, TableSlots};
use crate::types::{AbsCellKey, CellRange, FormulaEntry, FormulaError, Value};

#[cfg(test)]
thread_local! {
    /// Reads of a defined name on this thread ([`NameScope::read`]). Tests
    /// read it to count how often names were expanded, which no value shows
    /// and a timing shows only unreliably.
    pub(crate) static NAME_READS: Cell<usize> = const { Cell::new(0) };
}

/// Most nodes one name's formula may have, counting the names in it at
/// their own size. Past it the name returns `#NUM!`, as a LET does past its
/// expansion limit, so a chain of names that each use the next twice cannot
/// grow the time to read it without bound.
const EXPANSION_NODE_LIMIT: usize = 65_536;

/// The reach of a formula that is never read in place: a table reference is
/// bound for the reading cell, and a LAMBDA's body runs where it is called,
/// outside the read.
const NEVER_IN_PLACE: (u32, u32) = (u32::MAX, u32::MAX);

/// The store's defined names, one entry per name without case, by
/// [`NameId`]. An entry is made the first time a definition or a formula
/// names it and is kept for the store's life, so an id in a formula tree
/// always finds its entry.
#[derive(Default)]
pub(crate) struct NameTable {
    /// The ids and entries, made with the first name, so a store without
    /// names keeps no table.
    parts: Option<Box<NameParts>>,
    /// Names that formulas used first while the store was only read, so no
    /// entry could be added: ids past the entries, with no definition.
    /// [`NameTable::settle`] adds their entries.
    unsettled: RefCell<Option<Box<UnsettledNames>>>,
}

#[derive(Default)]
struct NameParts {
    /// Ids by folded name ([`workbook_name_key`]).
    ids: FxHashMap<Box<str>, NameId>,
    entries: Vec<NameEntry>,
}

/// A name's folded key and the spelling that first named it.
type KeyAndSpelling = (Box<str>, Box<str>);

/// A definition with its scope: a sheet handle, or `None` for the workbook.
type ScopedDefinition = (Option<SheetHandle>, DefinedName);

/// A formula cell: its sheet, row and column.
type FormulaCell = (SheetHandle, u32, u32);

#[derive(Default)]
struct UnsettledNames {
    ids: FxHashMap<Box<str>, NameId>,
    /// In id order.
    names: Vec<KeyAndSpelling>,
}

/// One name. Its folded key is held once, by the id lookup; the entry folds
/// its spelling when it needs the key.
struct NameEntry {
    /// What a use writes back while no scope defines the name: the
    /// spelling of the first formula or definition that named it.
    spelling: Box<str>,
    /// The name's definitions, the workbook's and sheets' own. Most names
    /// have one.
    definitions: Vec<ScopedDefinition>,
    /// What the entry is doing besides holding definitions: whether a
    /// formula cell's walk is inside its formula, or the use it stands for.
    role: Cell<EntryRole>,
}

impl NameEntry {
    /// The name and sheet this entry stands for when it is a sheet-qualified
    /// use (`Sheet2!Rate`).
    const fn qualified(&self) -> Option<QualifiedUse> {
        match self.role.get() {
            EntryRole::Qualifies(qualified) => Some(qualified),
            EntryRole::Idle | EntryRole::FollowedBy(_) => None,
        }
    }

    /// The name's formula definitions, in every scope.
    fn formulas_mut(&mut self) -> impl Iterator<Item = &mut Definition> {
        self.definitions
            .iter_mut()
            .filter_map(|(_, definition)| match definition {
                DefinedName::Formula(formula) => Some(&mut **formula),
                DefinedName::Range(_) => None,
            })
    }

    /// Follows `count` rows (or, with `columns`, columns) of `edited_sheet`
    /// moved from `from` to `to` in each definition; whether the name reads
    /// differently.
    fn move_references(
        &mut self,
        sheets: &[String],
        edited_sheet: SheetHandle,
        columns: bool,
        moved_lines: (u32, u32, u32),
    ) -> bool {
        let mut moved = false;
        for (_, definition) in &mut self.definitions {
            moved |= match definition {
                DefinedName::Formula(formula) => {
                    formula.move_references(sheets, edited_sheet, columns, moved_lines)
                }
                DefinedName::Range(range) if range.sheet == edited_sheet => {
                    move_range_lines(range, columns, moved_lines)
                }
                DefinedName::Range(_) => false,
            };
        }
        moved
    }

    /// Follows a block of cells that moves in each definition; whether the
    /// name reads differently.
    fn move_cells(&mut self, sheets: &[String], edit: &CellMove) -> bool {
        let mut moved = false;
        for (_, definition) in &mut self.definitions {
            moved |= match definition {
                DefinedName::Formula(formula) => formula.move_cells(sheets, edit),
                DefinedName::Range(range) => move_range_cells(range, edit),
            };
        }
        moved
    }
}

/// Follows `count` rows (or, with `columns`, columns) moved from `from` to
/// `to` in a named range on the edited sheet; whether its span changed.
fn move_range_lines(
    range: &mut NamedRangeRef,
    columns: bool,
    (from, count, to): (u32, u32, u32),
) -> bool {
    let (start, end) = if columns {
        (&mut range.col_start, &mut range.col_end)
    } else {
        (&mut range.row_start, &mut range.row_end)
    };
    let moved_to = moved_span(*start, *end, from, count, to);
    let differs = moved_to.is_some_and(|span| span != (*start, *end));
    if let Some(span) = moved_to {
        (*start, *end) = span;
    }
    differs
}

/// Follows a block of cells that moves in a named range, as a range in a
/// formula does; whether the range moved.
fn move_range_cells(range: &mut NamedRangeRef, edit: &CellMove) -> bool {
    let moved_to = edit.moved_range(
        range.sheet,
        (range.row_start, range.col_start),
        (range.row_end, range.col_end),
    );
    if let Some(moved) = moved_to {
        range.sheet = moved.sheet;
        (range.row_start, range.col_start) = (moved.row_start, moved.col_start);
        (range.row_end, range.col_end) = (moved.row_end, moved.col_end);
    }
    moved_to.is_some()
}

/// An entry's role while formulas read it. One field holds both cases, as
/// a qualified use has no definitions of its own, so no walk ever follows
/// it; the entry stays the size it was.
#[derive(Clone, Copy, PartialEq, Eq)]
enum EntryRole {
    /// A name no formula's walk is inside.
    Idle,
    /// The formula cell whose walk is inside this name's formula. A name
    /// met again inside its own formula, for the same cell, reads as
    /// undefined.
    FollowedBy(FormulaCell),
    /// A sheet-qualified use, which reads its name as on that sheet.
    Qualifies(QualifiedUse),
}

/// A use of a name qualified by a sheet of the workbook, as in
/// `'5 Day Roll'!RollLiquids`: it reads the name as a formula on that
/// sheet does, the sheet's own definition first, then the workbook's.
#[derive(Clone, Copy, PartialEq, Eq)]
struct QualifiedUse {
    name: NameId,
    /// The sheet handle, or [`SheetHandle::NONE`] once the sheet is removed: the
    /// use then reads `#REF!`, as in Excel.
    sheet: SheetHandle,
}

/// Joins the sheet handle and the name's key in the key of a qualified
/// use. No name or sheet handle holds it, and unlike `!`, which a linked
/// workbook's names hold, it marks no link.
const QUALIFIED_KEY_SEPARATOR: char = '\u{1}';

/// A name whose formula a cell is reading, and the cell that read it
/// before, to put back when the read ends.
type FollowedName<'a> = (&'a NameEntry, EntryRole);

/// A definition's scope, its name's spelling, and the definition.
pub(super) type DefinitionRow<'a> = (Option<SheetHandle>, &'a str, &'a DefinedName);

/// What [`NameTable::retain`] asks of each definition: its scope, its name's
/// spelling, and the definition, which it may change; `false` drops it.
pub(super) type KeepDefinition<'k> =
    dyn FnMut(Option<SheetHandle>, &str, &mut DefinedName) -> bool + 'k;

/// A named formula's scope, name and formula text.
pub(super) type FormulaSource<'a> = (Option<SheetHandle>, &'a str, &'a str);

/// A name's definition in one scope. A formula is boxed, so a named range,
/// the common definition, stays small in its name's list.
pub(super) enum DefinedName {
    Range(NamedRangeRef),
    Formula(Box<Definition>),
}

pub(super) struct Definition {
    name: String,
    /// The formula with its leading `=`, as the host reads it back.
    source: String,
    /// `source` parsed, with its sheet references bound. Its names stay as
    /// written; row, column and sheet edits rewrite it.
    ast: Ast,
    /// `ast` with its names bound to the table, its LAMBDA parameters
    /// numbered, and `#NUM!` in its place past [`EXPANSION_NODE_LIMIT`]:
    /// what reads of the name walk and evaluate. Bound again after every
    /// name change, since a call binds only to a name that holds a formula.
    expression: Ast,
    /// Whether the formula reads differently from different cells: it has a
    /// relative reference or a table reference.
    positional: bool,
    /// The nodes a read of `expression` walks, counting the names in it at
    /// their own sizes; worked out when the formulas are bound.
    nodes: Cell<Option<usize>>,
    /// Whether `expression` uses a name or calls a function that may be one,
    /// so a read of it can come back to this name; a read of any other
    /// formula needs no cycle guard.
    follows_names: bool,
    /// Whether every read of `expression` evaluates it as it is: it follows
    /// no names and is not one reference.
    plain: bool,
    /// One past the largest row and column a relative reference of
    /// `expression` names ([`relative_reach`], past the sheet when it uses
    /// another name): a cell whose row and column added to it stay in the
    /// sheet reads the formula in place. [`NEVER_IN_PLACE`] for a formula
    /// that reads a table or holds a LAMBDA.
    reach: (u32, u32),
    /// `Some` when a name `expression` uses can have another shape or facts
    /// on some sheet than the ones worked out for it: a workbook formula
    /// that uses a name some sheet defines in its own scope, directly or
    /// through other names. Such a formula is read in a copy whose name
    /// shapes are marked for the reading sheet ([`shapes`]), and this holds
    /// its facts as each sheet with names of its own reads it. A formula
    /// that reads alike everywhere pays only this one pointer.
    sheet_shapes: Option<Box<SheetFacts>>,
    /// What the formula does that the formulas using the name inherit,
    /// worked out when the names are bound, as the workbook reads it.
    facts: NameFacts,
}

/// The facts of a formula with [`Definition::sheet_shapes`] as each sheet
/// that defines a name in its own scope reads it: `(sheet, facts)` pairs.
/// Any other sheet reads [`Definition::facts`]. Worked out once per sheet
/// when the names are bound, so a read never works them out again for each
/// path to the name.
#[derive(Default, PartialEq, Eq)]
pub(super) struct SheetFacts(Vec<(SheetHandle, NameFacts)>);

impl Definition {
    /// A name defined by `source`, parsed and sheet-resolved into `ast`, before
    /// the bind pass fills its expression and what is worked out from it.
    fn parsed(name: String, source: String, ast: Ast) -> Self {
        Self {
            name,
            source,
            ast,
            expression: Ast::Missing,
            positional: false,
            nodes: Cell::new(None),
            follows_names: true,
            plain: false,
            reach: NEVER_IN_PLACE,
            sheet_shapes: None,
            facts: NameFacts::default(),
        }
    }

    /// Whether the formula reads differently on some sheet; see
    /// [`Self::sheet_shapes`].
    const fn sheet_shapes(&self) -> bool {
        self.sheet_shapes.is_some()
    }

    /// The facts of the formula as a formula on `sheet` reads it.
    fn facts_on(&self, sheet: SheetHandle) -> NameFacts {
        self.sheet_shapes
            .as_ref()
            .and_then(|by_sheet| {
                by_sheet
                    .0
                    .iter()
                    .find_map(|&(own, facts)| (own == sheet).then_some(facts))
            })
            .unwrap_or(self.facts)
    }
}

/// What a name's formula does that the formulas using the name inherit:
/// whether it evaluates to an array, calls a volatile function, has a spill
/// or runtime reference, calls SUBTOTAL or GETPIVOTDATA, or is a union of
/// areas. Worked out once per definition when the names are bound
/// ([`CellStore::mark_definition_shapes`]), so the walks that bind a formula
/// read one byte per name instead of reading and walking its formula.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct NameFacts(u8);

impl NameFacts {
    pub(crate) const ARRAY: Self = Self(1);
    pub(crate) const VOLATILE: Self = Self(1 << 1);
    pub(crate) const SPILL_REFS: Self = Self(1 << 2);
    pub(crate) const CALLS_SUBTOTAL: Self = Self(1 << 3);
    pub(crate) const CALLS_PIVOT_DATA: Self = Self(1 << 4);
    /// The formula is a union of areas, such as `Data!$A$1,Data!$A$3`, so
    /// the functions that read a union read the name as one.
    pub(crate) const UNION: Self = Self(1 << 5);

    pub(crate) const fn has(self, fact: Self) -> bool {
        self.0 & fact.0 != 0
    }

    /// These facts, with `fact` added when it `holds`.
    pub(crate) const fn with(self, fact: Self, holds: bool) -> Self {
        if holds {
            Self(self.0 | fact.0)
        } else {
            self
        }
    }
}

/// What a defined name stands for in the formula being read.
enum NameView<'a> {
    /// No definition for the formula's sheet: `#NAME?`. A name met again
    /// inside its own formula reads as undefined too.
    Undefined,
    /// A name of a linked workbook that the link does not hold: `#REF!`, as
    /// in Excel.
    Linked,
    /// A range. A name whose formula is one cell or range reference reads as
    /// one, so functions that take a reference accept it.
    Range(CellRange),
    /// The name's formula, the same for every cell that reads it. It reads
    /// unqualified references on the sheet of the formula that uses it.
    Formula(&'a Ast),
    /// The name's formula, read with its relative references moved by the
    /// reading cell's row and column.
    Shifted(&'a Ast, (u32, u32)),
    /// The name's formula placed in a copy for the cell that reads it.
    Placed(Box<Ast>),
}

/// What a defined name stands for when it is read with no guard and no copy
/// ([`NameScope::in_place`]).
pub(crate) enum InPlace<'a> {
    /// A named range.
    Range(CellRange),
    /// The name's formula, the same for every cell that reads it.
    Formula(&'a Ast),
    /// The name's formula, read with its relative references moved by this
    /// row and column, the reading cell's.
    Shifted(&'a Ast, (u32, u32)),
}

const fn range_cells(range: &NamedRangeRef) -> CellRange {
    CellRange::new(
        range.sheet,
        range.row_start,
        range.col_start,
        range.row_end,
        range.col_end,
    )
}

/// One read of a defined name by a formula ([`NameScope::read`]). While it
/// lives, a use of the name inside the name's own formula, for the same
/// cell, reads as undefined; dropping it ends that.
pub(crate) struct NameRead<'a> {
    view: NameView<'a>,
    followed: Option<FollowedName<'a>>,
}

impl<'a> NameRead<'a> {
    const fn unguarded(view: NameView<'a>) -> Self {
        Self {
            view,
            followed: None,
        }
    }

    /// The name's formula: as defined, or placed in a copy for the reading
    /// cell; `None` for a range or an undefined name. A shifted formula comes
    /// as defined, so this serves walks of its shape and of the functions it
    /// calls; what reads its references goes through [`Self::with_formula`].
    pub(crate) fn formula(&self) -> Option<&Ast> {
        match &self.view {
            NameView::Formula(expression) | NameView::Shifted(expression, _) => Some(expression),
            NameView::Placed(expression) => Some(expression),
            NameView::Undefined | NameView::Linked | NameView::Range(_) => None,
        }
    }

    /// `read` of the name's formula with its references where the reading
    /// cell reads them: a shifted formula under its shift, a placed copy
    /// under none (it is placed already), and a formula every cell reads
    /// alike under the enclosing shift, which moves none of its references.
    /// `None` for a range or an undefined name.
    pub(crate) fn with_formula<T>(&self, read: impl FnOnce(&Ast) -> T) -> Option<T> {
        match &self.view {
            NameView::Formula(expression) => Some(read(expression)),
            NameView::Shifted(expression, shift) => Some(read_shifted(*shift, || read(expression))),
            NameView::Placed(expression) => Some(read_shifted((0, 0), || read(expression))),
            NameView::Undefined | NameView::Linked | NameView::Range(_) => None,
        }
    }

    /// The name's formula in a copy placed for the reading cell, for a
    /// rewrite that evaluates the copy in the name's place.
    pub(crate) fn placed_formula(&self) -> Option<Ast> {
        match &self.view {
            NameView::Formula(expression) => Some((*expression).clone()),
            NameView::Shifted(expression, (row, column)) => {
                let mut placed = (*expression).clone();
                translate_name_refs(&mut placed, *row, *column);
                Some(placed)
            }
            NameView::Placed(expression) => Some((**expression).clone()),
            NameView::Undefined | NameView::Linked | NameView::Range(_) => None,
        }
    }

    /// The range the name stands for, also when its formula is one
    /// reference.
    pub(crate) const fn range(&self) -> Option<CellRange> {
        match &self.view {
            NameView::Range(range) => Some(*range),
            NameView::Undefined
            | NameView::Linked
            | NameView::Formula(_)
            | NameView::Shifted(..)
            | NameView::Placed(_) => None,
        }
    }

    /// The error an undefined name is: `#NAME?`, or `#REF!` for a linked
    /// workbook's name the link does not hold.
    pub(crate) const fn error(&self) -> Option<FormulaError> {
        match &self.view {
            NameView::Undefined => Some(FormulaError::Name),
            NameView::Linked => Some(FormulaError::Ref),
            NameView::Range(_)
            | NameView::Formula(_)
            | NameView::Shifted(..)
            | NameView::Placed(_) => None,
        }
    }
}

impl Drop for NameRead<'_> {
    fn drop(&mut self) {
        if let Some((entry, previous)) = self.followed {
            entry.role.set(previous);
        }
    }
}

/// What formulas bind defined names and table references to: the name
/// table, and the table slots, which also place a name's table references.
/// One part of the store, so a [`NameScope`] borrows it as one word.
#[derive(Default)]
pub(crate) struct Bindings {
    pub(crate) names: NameTable,
    pub(crate) tables: TableSlots,
}

/// A walk over a name's formula, read through the scope of the formula that
/// uses the name; see [`NameScope::formula_satisfies_family`].
pub(crate) type FormulaTest = fn(&Ast, NameScope<'_>) -> bool;

/// The formula a walk is in, for reading the defined names of its tree: the
/// store's [`Bindings`] and the formula's sheet, which picks each name's
/// scope. It borrows only that part of the store, so an edit can walk the
/// formulas of its sheets while it holds it. Two words, so WebAssembly
/// passes it in registers, not in memory.
#[derive(Clone, Copy)]
pub(crate) struct NameScope<'a> {
    bindings: &'a Bindings,
    pub(crate) sheet: SheetHandle,
}

impl<'a> NameScope<'a> {
    pub(crate) const fn new(bindings: &'a Bindings, sheet: SheetHandle) -> Self {
        Self { bindings, sheet }
    }

    pub(crate) const fn table(self) -> &'a NameTable {
        &self.bindings.names
    }

    /// The table slots, which place a name's table references.
    pub(crate) const fn tables(self) -> &'a TableSlots {
        &self.bindings.tables
    }

    /// The facts of the name `id` for this sheet: a range's (an array when
    /// it has more than one cell), its formula's as worked out for this
    /// sheet when the names were bound, or none while it is undefined.
    #[inline]
    pub(crate) fn facts(self, id: NameId) -> NameFacts {
        let Some((entry, on)) = self.table().entry_on(id, self.sheet) else {
            return NameFacts::default();
        };
        match NameTable::definition_for(entry, on) {
            None => NameFacts::default(),
            Some(DefinedName::Range(range)) => NameFacts::default().with(
                NameFacts::ARRAY,
                range.row_start != range.row_end || range.col_start != range.col_end,
            ),
            Some(DefinedName::Formula(formula)) => formula.facts_on(self.sheet),
        }
    }

    /// What `id` stands for when it can be read with no cycle guard and no
    /// copy: a named range, or a formula that follows no names and is not
    /// one reference, read alike by every cell or moved by the cell being
    /// read's row and column without leaving the sheet. What evaluation and
    /// the walks that bind a formula read without [`Self::read`]; inline,
    /// since they meet it at every use of a name.
    #[inline]
    pub(crate) fn in_place(self, id: NameId) -> Option<InPlace<'a>> {
        let (entry, on) = self.table().entry_on(id, self.sheet)?;
        match NameTable::definition_for(entry, on)? {
            DefinedName::Range(range) => Some(InPlace::Range(range_cells(range))),
            DefinedName::Formula(formula) if formula.plain => {
                if !formula.positional {
                    return Some(InPlace::Formula(&formula.expression));
                }
                let origin = current_formula_origin().unwrap_or_default();
                formula
                    .fits_at(origin)
                    .then_some(InPlace::Shifted(&formula.expression, origin))
            }
            DefinedName::Formula(_) => None,
        }
    }

    /// The cells `id` names for the cell being read, when it names a range
    /// or a formula that is one reference. Out of line, so a walk that only
    /// asks for a range keeps no [`NameRead`] in its own frame: on
    /// WebAssembly a local held in memory gives the whole function a stack
    /// frame, on every path. The `_family` suffix keeps wasm-opt from
    /// inlining it back.
    #[inline(never)]
    pub(crate) fn range_family(self, id: NameId) -> Option<CellRange> {
        self.read(id).range()
    }

    /// Whether `test` holds for the formula `id` holds, as
    /// [`NameRead::formula`] gives it, read through this scope; `false` for
    /// a range or an undefined name. Out of line, as [`Self::range_family`]
    /// is, for the walks that look through a name's formula. `test` is a
    /// function, not a closure, so the walk keeps nothing in memory for it.
    #[inline(never)]
    pub(crate) fn formula_satisfies_family(self, id: NameId, test: FormulaTest) -> bool {
        self.read(id)
            .formula()
            .is_some_and(|expression| test(expression, self))
    }

    /// Read the name `id` for the formula on [`Self::sheet`] at the cell that
    /// is being evaluated or bound (`current_formula_origin`). Out of line:
    /// every walk that meets a name calls it. A formula that can come back
    /// to its name, or that must be placed in a copy, takes the cold
    /// [`Self::guarded_read`].
    #[inline(never)]
    pub(crate) fn read(self, id: NameId) -> NameRead<'a> {
        #[cfg(test)]
        NAME_READS.with(|reads| reads.set(reads.get() + 1));
        let Some((entry, on)) = self.table().entry_on(id, self.sheet) else {
            return NameRead::unguarded(if self.table().unsettled_is_linked(id) {
                NameView::Linked
            } else {
                NameView::Undefined
            });
        };
        let view = match NameTable::definition_for(entry, on) {
            None if entry.spelling.contains('!') => NameView::Linked,
            None => NameView::Undefined,
            Some(DefinedName::Range(range)) => NameView::Range(range_cells(range)),
            Some(DefinedName::Formula(formula)) if formula.follows_names => {
                return self.guarded_read(entry, formula)
            }
            Some(DefinedName::Formula(formula)) => match self.view_in_place(formula) {
                Some(view) => view,
                None => return self.guarded_read(entry, formula),
            },
        };
        NameRead::unguarded(view)
    }

    /// What `formula` stands for at the cell being read when it needs no
    /// copy: a range when it is one reference, else the formula, shifted
    /// when it is positional. `None` when it must be placed in a copy.
    fn view_in_place(self, formula: &'a Definition) -> Option<NameView<'a>> {
        if shapes::read_in_copy(formula) {
            return None;
        }
        let shift = if formula.positional {
            let origin = current_formula_origin().unwrap_or_default();
            if !formula.fits_at(origin) {
                return None;
            }
            origin
        } else {
            (0, 0)
        };
        Some(
            match reference_target(&formula.expression, self.sheet, shift) {
                Some(range) => NameView::Range(range),
                None if formula.positional => NameView::Shifted(&formula.expression, shift),
                None => NameView::Formula(&formula.expression),
            },
        )
    }

    /// The read of a formula that follows names, guarded so that a use of
    /// the name inside its own formula, for the same cell, reads as
    /// undefined, or of one placed in a copy for the cell being read.
    #[cold]
    #[inline(never)]
    fn guarded_read(self, entry: &'a NameEntry, formula: &'a Definition) -> NameRead<'a> {
        let (row, column) = current_formula_origin().unwrap_or_default();
        let cell = (self.sheet, row, column);
        if formula.follows_names && entry.role.get() == EntryRole::FollowedBy(cell) {
            return NameRead::unguarded(NameView::Undefined);
        }
        let mut view = self.view_in_place(formula).unwrap_or_else(|| {
            let placed = formula.placed(self.sheet, row, column, self.tables());
            reference_target(&placed, self.sheet, (0, 0))
                .map_or(NameView::Placed(placed), NameView::Range)
        });
        let followed = (formula.follows_names && !matches!(view, NameView::Range(_)))
            .then(|| (entry, entry.role.replace(EntryRole::FollowedBy(cell))));
        // With the guard up, marking the copy can read the names in it.
        if let NameView::Placed(tree) = &mut view {
            shapes::mark_copy(tree, formula, self);
        }
        NameRead { view, followed }
    }

    /// What a use of `id` writes, as [`NameTable::write_spelling`] does.
    pub(crate) fn spelling(self, id: NameId) -> String {
        let mut out = String::new();
        self.table().write_spelling(id, &[], &mut out);
        out
    }

    /// The formula the name `id` holds for this sheet, as it is defined.
    fn formula(self, id: NameId) -> Option<&'a Ast> {
        let (entry, on) = self.table().entry_on(id, self.sheet)?;
        match NameTable::definition_for(entry, on)? {
            DefinedName::Formula(formula) => Some(&formula.expression),
            DefinedName::Range(_) => None,
        }
    }

    /// The expression that a LET binding's use or a defined name stands
    /// for, through any number of them: what a function argument such as
    /// `MAP(A1:A3,MYFN)` passes. A name's formula is read as it is defined:
    /// placing it for a cell moves its references, not its shape.
    pub(crate) fn bound_value<'t>(self, ast: &'t Ast) -> &'t Ast
    where
        'a: 't,
    {
        let mut expression = ast;
        for _ in 0..crate::types::FORMULA_RECURSION_LIMIT {
            expression = match expression {
                Ast::LetSlot {
                    expression: bound, ..
                } => bound,
                Ast::DefinedName(id, _) => match self.formula(*id) {
                    Some(formula) => formula,
                    None => return expression,
                },
                Ast::Num(_)
                | Ast::Str(_)
                | Ast::Bool(_)
                | Ast::Error(_)
                | Ast::Missing
                | Ast::Parameter { .. }
                | Ast::Lambda(_)
                | Ast::RegexPattern(_)
                | Ast::Name(_)
                | Ast::UnresolvedStructured(_)
                | Ast::Structured(_)
                | Ast::Cell(..)
                | Ast::SheetCell(..)
                | Ast::AbsCell(..)
                | Ast::Range(..)
                | Ast::SheetRange(..)
                | Ast::AbsRange(..)
                | Ast::SheetSpan(_)
                | Ast::InvalidRef
                | Ast::Func(..)
                | Ast::UnknownFunc(..)
                | Ast::Bin(..)
                | Ast::Cmp(..)
                | Ast::Neg(..)
                | Ast::Pos(..)
                | Ast::Percent(..)
                | Ast::LetName { .. }
                | Ast::Array { .. } => return expression,
            };
        }
        expression
    }
}

impl NameTable {
    /// The id of `key`, a folded name, making its entry with `spelling` when
    /// the table has none.
    fn intern(&self, key: String, spelling: &str) -> Option<NameId> {
        if let Some(id) = self.id(&key) {
            return Some(id);
        }
        let mut pending = self.unsettled.try_borrow_mut().ok()?;
        let unsettled = pending.get_or_insert_with(Box::default);
        if let Some(&id) = unsettled.ids.get(key.as_str()) {
            return Some(id);
        }
        let id = NameId::at(self.entries().len() + unsettled.names.len())?;
        let boxed_key: Box<str> = key.into_boxed_str();
        unsettled.names.push((boxed_key.clone(), spelling.into()));
        unsettled.ids.insert(boxed_key, id);
        Some(id)
    }

    /// The id of the use of `key`, a folded name, qualified by the sheet
    /// `sheet` and written `written` (`Sheet2!Rate`), making its entry and
    /// the name's when the table has none.
    fn intern_qualified(
        &self,
        sheet: SheetHandle,
        key: String,
        spelling: &str,
        written: &str,
    ) -> Option<NameId> {
        let qualified_key = format!("{}{QUALIFIED_KEY_SEPARATOR}{key}", sheet.raw());
        self.intern(key, spelling)?;
        self.intern(qualified_key, written)
    }

    /// Add the entries of the names formulas used first while the store
    /// was only read. Every change to the table settles first, so an
    /// unsettled id is always the next entry's.
    fn settle(&mut self) {
        let Some(unsettled) = self.unsettled.get_mut().take() else {
            return;
        };
        let parts = self.parts.get_or_insert_with(Box::default);
        // Most workbooks have a few names: the first entries take only the
        // room they need, later ones grow the list as usual.
        if parts.entries.capacity() == 0 {
            parts.entries.reserve_exact(unsettled.names.len());
        }
        for ((key, spelling), index) in unsettled.names.into_iter().zip(parts.entries.len()..) {
            let Some(id) = NameId::at(index) else {
                return;
            };
            // A qualified use comes after its name, which is settled first.
            let qualified =
                key.split_once(QUALIFIED_KEY_SEPARATOR)
                    .and_then(|(sheet, name_key)| {
                        Some(QualifiedUse {
                            name: *parts.ids.get(name_key)?,
                            sheet: SheetHandle::from_raw(sheet.parse().ok()?),
                        })
                    });
            parts.entries.push(NameEntry {
                spelling,
                definitions: Vec::new(),
                role: Cell::new(qualified.map_or(EntryRole::Idle, EntryRole::Qualifies)),
            });
            parts.ids.insert(key, id);
        }
    }

    /// The entry whose definitions a use of `id` in a formula on `sheet`
    /// reads, and the sheet that picks among them: for a sheet-qualified
    /// use, its name and that sheet. A use whose sheet was removed keeps
    /// its own entry, which has no definitions and reads `#REF!`.
    #[inline]
    fn entry_on(&self, id: NameId, sheet: SheetHandle) -> Option<(&NameEntry, SheetHandle)> {
        let Some(entry) = self.entry(id) else {
            // A use bound while the store was only read: its name may be
            // defined already.
            let qualified = self.unsettled_qualified(id)?;
            return Some((self.entry(qualified.name)?, qualified.sheet));
        };
        match entry.qualified() {
            Some(QualifiedUse { name, sheet: own }) if !own.is_none() => {
                Some((self.entry(name)?, own))
            }
            Some(_) | None => Some((entry, sheet)),
        }
    }

    /// The name and sheet of `id` when it is a sheet-qualified use, settled
    /// or not.
    fn qualified_use(&self, id: NameId) -> Option<QualifiedUse> {
        match self.entry(id) {
            Some(entry) => entry.qualified(),
            None => self.unsettled_qualified(id),
        }
    }

    /// The name and sheet of the unsettled use `id` from its key, when its
    /// name is settled.
    #[cold]
    fn unsettled_qualified(&self, id: NameId) -> Option<QualifiedUse> {
        let unsettled = self.unsettled.try_borrow().ok()?;
        let index = id.index().checked_sub(self.entries().len())?;
        let (key, _) = unsettled.as_deref()?.names.get(index)?;
        let (sheet, name_key) = key.split_once(QUALIFIED_KEY_SEPARATOR)?;
        Some(QualifiedUse {
            name: self.id(name_key)?,
            sheet: SheetHandle::from_raw(sheet.parse().ok()?),
        })
    }

    /// Make the uses qualified by the removed sheet `handle` read `#REF!`,
    /// adding the keys of the names they read to `changed`, so the formulas
    /// that use them are read again.
    pub(super) fn forget_qualifying_sheet(&self, handle: SheetHandle, changed: &mut Vec<String>) {
        let mut names = Vec::new();
        for entry in self.entries() {
            if let Some(qualified) = entry.qualified().filter(|use_| use_.sheet == handle) {
                entry.role.set(EntryRole::Qualifies(QualifiedUse {
                    sheet: SheetHandle::NONE,
                    ..qualified
                }));
                names.push(qualified.name);
            }
        }
        for name in names {
            if let Some(entry) = self.entry(name) {
                changed.push(workbook_name_key(&entry.spelling));
            }
        }
    }

    /// The sheet-qualified uses of the names `ids`, which read them.
    fn qualified_uses_of(&self, ids: &[NameId]) -> Vec<NameId> {
        self.entries()
            .iter()
            .zip(0..)
            .filter_map(|(entry, index)| {
                let qualified = entry.qualified()?;
                ids.contains(&qualified.name)
                    .then(|| NameId::at(index))
                    .flatten()
            })
            .collect()
    }

    /// The table with every used name settled, for a change.
    pub(super) fn settled(&mut self) -> &mut Self {
        self.settle();
        self
    }

    /// The entries, by id; none before the first name.
    fn entries(&self) -> &[NameEntry] {
        self.parts.as_deref().map_or(&[], |parts| &parts.entries)
    }

    /// The entries to change in place; none before the first name.
    fn entries_mut(&mut self) -> &mut [NameEntry] {
        match self.parts.as_deref_mut() {
            Some(parts) => &mut parts.entries,
            None => &mut [],
        }
    }

    /// Whether the unsettled name `id` is a linked workbook's.
    fn unsettled_is_linked(&self, id: NameId) -> bool {
        self.unsettled_key_holds(id, '!')
    }

    /// Whether the key of the unsettled name `id` holds `marker`.
    fn unsettled_key_holds(&self, id: NameId, marker: char) -> bool {
        self.unsettled.try_borrow().is_ok_and(|unsettled| {
            let names = unsettled
                .as_deref()
                .map_or(&[][..], |pending| &pending.names);
            id.index()
                .checked_sub(self.entries().len())
                .and_then(|index| names.get(index))
                .is_some_and(|(key, _)| key.contains(marker))
        })
    }

    /// Whether a use of `id` is qualified by a sheet of this workbook, as
    /// `Sheet2!Rate` is, so a sheet rename rewrites its text.
    pub(crate) fn is_sheet_qualified(&self, id: NameId) -> bool {
        self.entry(id).map_or_else(
            || self.unsettled_key_holds(id, QUALIFIED_KEY_SEPARATOR),
            |entry| entry.qualified().is_some(),
        )
    }

    /// Whether a use of `id` is written with a qualifier: a sheet's of this
    /// workbook, or another workbook's (`Budget.xlsx!Total`).
    pub(crate) fn is_written_qualified(&self, id: NameId) -> bool {
        self.is_sheet_qualified(id)
            || self.entry(id).map_or_else(
                || self.unsettled_is_linked(id),
                |entry| entry.spelling.contains('!'),
            )
    }

    /// Whether `ast` uses a name qualified by the sheet `handle`.
    pub(crate) fn uses_qualifying_sheet(&self, ast: &Ast, handle: SheetHandle) -> bool {
        let qualifies = |id: NameId| {
            self.qualified_use(id)
                .is_some_and(|qualified| qualified.sheet == handle)
        };
        let mut found = false;
        walk(ast, &mut |node| {
            found |= matches!(node, Ast::DefinedName(id, _) if qualifies(*id));
        });
        found
    }

    pub(super) fn id(&self, key: &str) -> Option<NameId> {
        self.parts.as_deref()?.ids.get(key).copied()
    }

    fn entry(&self, id: NameId) -> Option<&NameEntry> {
        self.entries().get(id.index())
    }

    /// Whether `id` holds a formula for a formula on `sheet`, so a call of it
    /// calls that formula's value.
    fn holds_formula(&self, id: NameId, sheet: SheetHandle) -> bool {
        self.entry_on(id, sheet).is_some_and(|(entry, on)| {
            matches!(
                Self::definition_for(entry, on),
                Some(DefinedName::Formula(_))
            )
        })
    }

    /// The id of the name written `name` when it holds a formula for a
    /// formula on `sheet`.
    pub(crate) fn formula_id(&self, name: &str, sheet: SheetHandle) -> Option<NameId> {
        let id = self.id(&workbook_name_key(name))?;
        self.holds_formula(id, sheet).then_some(id)
    }

    /// The definition of `id` in exactly `scope`.
    fn defined_at(&self, scope: Option<SheetHandle>, id: NameId) -> Option<&DefinedName> {
        self.entry(id)?
            .definitions
            .iter()
            .find_map(|(defined, definition)| (*defined == scope).then_some(definition))
    }

    /// The formula at `(entry, definition)` positions of the table, to bind
    /// it again.
    fn formula_at_position(
        &mut self,
        (entry, definition): (usize, usize),
    ) -> Option<&mut Definition> {
        match self
            .entries_mut()
            .get_mut(entry)?
            .definitions
            .get_mut(definition)?
        {
            (_, DefinedName::Formula(formula)) => Some(&mut **formula),
            (_, DefinedName::Range(_)) => None,
        }
    }

    /// The definition of `key` in exactly `scope`.
    pub(super) fn get(&self, scope: Option<SheetHandle>, key: &str) -> Option<&DefinedName> {
        self.defined_at(scope, self.id(key)?)
    }

    /// Define `key` in `scope` as `definition`, replacing the one there.
    pub(super) fn insert(
        &mut self,
        scope: Option<SheetHandle>,
        key: String,
        spelling: &str,
        definition: DefinedName,
    ) {
        self.settle();
        let id = self.intern(key, spelling);
        self.settle();
        let Some(entry) = id.and_then(|found| self.entries_mut().get_mut(found.index())) else {
            return;
        };
        if let Some(slot) = entry
            .definitions
            .iter_mut()
            .find(|(defined, _)| *defined == scope)
        {
            slot.1 = definition;
        } else {
            // Most names have one definition.
            entry.definitions.reserve_exact(1);
            entry.definitions.push((scope, definition));
        }
    }

    /// Remove the definition of `key` in `scope`; whether there was one.
    pub(super) fn remove(&mut self, scope: Option<SheetHandle>, key: &str) -> bool {
        let Some(id) = self.id(key) else {
            return false;
        };
        let Some(entry) = self.entries_mut().get_mut(id.index()) else {
            return false;
        };
        let before = entry.definitions.len();
        entry.definitions.retain(|(defined, _)| *defined != scope);
        let removed = entry.definitions.len() != before;
        // A name left with no definition frees its list; its entry stays.
        if entry.definitions.is_empty() {
            entry.definitions = Vec::new();
        }
        removed
    }

    pub(super) fn defines(&self, key: &str) -> bool {
        self.id(key)
            .and_then(|id| self.entry(id))
            .is_some_and(|entry| !entry.definitions.is_empty())
    }

    /// Every definition with its scope and its name's spelling, which
    /// [`workbook_name_key`] folds to the name's key.
    pub(super) fn definitions(&self) -> impl Iterator<Item = DefinitionRow<'_>> + '_ {
        self.entries().iter().flat_map(|entry| {
            entry
                .definitions
                .iter()
                .map(move |(scope, definition)| (*scope, &*entry.spelling, definition))
        })
    }

    /// Keep only the definitions `keep` accepts; it gets each one's scope and
    /// its name's spelling, and may change it. Takes a `dyn` closure so each
    /// caller shares one copy of the walk.
    pub(super) fn retain(&mut self, keep: &mut KeepDefinition<'_>) {
        for entry in self.entries_mut() {
            let spelling = &entry.spelling;
            entry
                .definitions
                .retain_mut(|(scope, definition)| keep(*scope, spelling, definition));
        }
    }

    /// The definition a formula on `sheet` reads: the sheet's own, then the
    /// workbook's. Most names have one definition, checked without a loop.
    #[inline]
    fn definition_for(entry: &NameEntry, sheet: SheetHandle) -> Option<&DefinedName> {
        if let [(scope, definition)] = entry.definitions.as_slice() {
            return scope.is_none_or(|own| own == sheet).then_some(definition);
        }
        let mut workbook = None;
        for (scope, definition) in &entry.definitions {
            match scope {
                Some(own) if *own == sheet => return Some(definition),
                Some(_) => {}
                None => workbook = Some(definition),
            }
        }
        workbook
    }

    /// Write what a formula writes for a use of `id`: the spelling of the
    /// workbook's definition, else of any definition, else of the first use.
    /// A sheet-qualified use writes its sheet's name from `sheets`, by
    /// handle, first (`'5 Day Roll'!RollLiquids`), and `#REF!` once that
    /// sheet is removed.
    pub(crate) fn write_spelling(&self, id: NameId, sheets: &[String], out: &mut String) {
        let Some(entry) = self.entry(id) else {
            self.write_unsettled_spelling(id, out);
            return;
        };
        if let Some(QualifiedUse { name, sheet }) = entry.qualified() {
            let Some(sheet_name) = sheets.get(sheet.index()) else {
                // No sheet names to write with, or the sheet is removed.
                out.push_str(unqualified_spelling(entry, sheet));
                return;
            };
            write_sheet_name(sheet_name, sheet_name_needs_quotes(sheet_name), out);
            out.push('!');
            self.write_spelling(name, sheets, out);
            return;
        }
        let defined = entry
            .definitions
            .iter()
            .min_by_key(|(scope, _)| scope.is_some())
            .map(|(_, definition)| match definition {
                DefinedName::Range(range) => range.name.as_str(),
                DefinedName::Formula(formula) => formula.name.as_str(),
            });
        out.push_str(defined.unwrap_or(&entry.spelling));
    }

    /// Writes the spelling of a name that a read-only pass met first, which
    /// is not in the table yet.
    fn write_unsettled_spelling(&self, id: NameId, out: &mut String) {
        let Ok(unsettled) = self.unsettled.try_borrow() else {
            return;
        };
        let index = id.index().saturating_sub(self.entries().len());
        let names = unsettled
            .as_deref()
            .map_or(&[][..], |pending| &pending.names);
        if let Some((_, spelling)) = names.get(index) {
            out.push_str(spelling);
        }
    }

    /// Adds to `changed` every name whose formula uses a name in it.
    fn add_direct_users(&self, changed: &mut Vec<String>) {
        for (_, spelling, definition) in self.definitions() {
            let DefinedName::Formula(formula) = definition else {
                continue;
            };
            let key = workbook_name_key(spelling);
            if changed.contains(&key) {
                continue;
            }
            let mut uses = NameUses::default();
            used_names(&formula.ast, &mut uses);
            if uses
                .names
                .iter()
                .any(|name| changed.contains(&workbook_name_key(name)))
            {
                changed.push(key);
            }
        }
    }

    fn add_memory(&self, metadata: &mut MemoryOwnerStats) {
        let Some(parts) = self.parts.as_deref() else {
            return;
        };
        metadata.add_payload(size_of::<NameParts>(), size_of::<NameParts>());
        metadata.add_hash_table::<Box<str>, NameId>(parts.ids.len(), parts.ids.capacity());
        for key in parts.ids.keys() {
            metadata.add_payload(key.len(), key.len());
        }
        let bytes = parts.entries.capacity() * size_of::<NameEntry>();
        metadata.add_payload(parts.entries.len() * size_of::<NameEntry>(), bytes);
        for entry in &parts.entries {
            metadata.add_payload(entry.spelling.len(), entry.spelling.len());
            let bytes = entry.definitions.capacity() * size_of::<ScopedDefinition>();
            metadata.add_payload(bytes, bytes);
            for (_, definition) in &entry.definitions {
                add_definition_memory(definition, metadata);
            }
        }
    }
}

/// What a qualified use writes when it has no sheet name to write: `#REF!`
/// once its sheet is removed, else its own spelling.
fn unqualified_spelling(entry: &NameEntry, sheet: SheetHandle) -> &str {
    if sheet.is_none() {
        "#REF!"
    } else {
        &entry.spelling
    }
}

fn add_definition_memory(definition: &DefinedName, metadata: &mut MemoryOwnerStats) {
    match definition {
        DefinedName::Range(range) => {
            metadata.add_payload(range.name.len(), range.name.capacity());
        }
        DefinedName::Formula(formula) => {
            let bytes = size_of::<Definition>();
            metadata.add_payload(bytes, bytes);
            metadata.add_payload(formula.name.len(), formula.name.capacity());
            metadata.add_payload(formula.source.len(), formula.source.capacity());
            formula.ast.heap_memory_stats(metadata);
            formula.expression.heap_memory_stats(metadata);
        }
    }
}

/// Gives a name's formula its newly bound `expression` and the facts read
/// from it.
fn set_bound_expression(formula: &mut Definition, expression: Ast) {
    formula.expression = expression;
    formula.positional = is_positional(&formula.expression);
    let mut reads_tables = false;
    for_each_table_ref(&formula.expression, &mut |_| reads_tables = true);
    formula.follows_names = follows_names(&formula.expression);
    formula.plain = !formula.follows_names
        && reference_target(&formula.expression, SheetHandle::NONE, (0, 0)).is_none();
    formula.reach = if reads_tables || holds_lambda(&formula.expression) {
        NEVER_IN_PLACE
    } else {
        relative_reach(&formula.expression)
    };
    formula.nodes.set(None);
}

impl Definition {
    /// Follows `count` rows (or, with `columns`, columns) of `edited_sheet`
    /// moved from `from` to `to`; whether the formula reads differently.
    fn move_references(
        &mut self,
        sheets: &[String],
        edited_sheet: SheetHandle,
        columns: bool,
        moved_lines: (u32, u32, u32),
    ) -> bool {
        self.positional
            | self.rewrite(sheets, |ast| {
                move_refs(ast, edited_sheet, SheetHandle::NONE, columns, moved_lines)
            })
    }

    /// Follows a block of cells that moves, as a cell's formula does;
    /// whether the formula reads differently.
    fn move_cells(&mut self, sheets: &[String], edit: &CellMove) -> bool {
        self.positional | self.rewrite(sheets, |ast| move_cell_refs(ast, SheetHandle::NONE, edit))
    }

    /// Whether a cell at `(row, column)` reads the formula in place: moved by
    /// that row and column, every relative reference stays in the sheet.
    #[inline]
    const fn fits_at(&self, (row, column): (u32, u32)) -> bool {
        row.saturating_add(self.reach.0) <= SHEET_ROWS
            && column.saturating_add(self.reach.1) <= SHEET_COLS
    }

    /// `expression` placed for the cell at (`row`, `column`) on `sheet`: its
    /// relative references moved there and its table references bound.
    fn placed(&self, sheet: SheetHandle, row: u32, column: u32, tables: &TableSlots) -> Box<Ast> {
        let mut tree = Box::new(self.expression.clone());
        translate_name_refs(&mut tree, row, column);
        resolve_structured_refs(
            &mut tree,
            sheet,
            row,
            column,
            &|written, at, at_row, at_col| {
                tables.bind(
                    written,
                    AbsCellKey {
                        sheet: at,
                        row: at_row,
                        column: at_col,
                    },
                )
            },
        );
        tree
    }

    /// Rewrite the tree with `rewrite`; the source follows a changed tree in
    /// the references it writes differently. A definition's table
    /// references stay unbound, so only sheet names are needed.
    fn rewrite(&mut self, sheets: &[String], rewrite: impl FnOnce(&mut Ast) -> bool) -> bool {
        if !rewrite(&mut self.ast) {
            return false;
        }
        let names = WrittenNames {
            sheets,
            tables: None,
            names: None,
        };
        self.source = write_references(&self.source, &self.ast, &names);
        true
    }
}

#[wasm_bindgen]
impl CellStore {
    /// Define `name` in `scope` (a sheet handle, or -1 for the workbook) as
    /// `source`, a formula with its leading `=` whose relative references
    /// are relative to A1. It replaces a range or formula of the same name
    /// and scope. Rejects a name that is not formula-safe or that a table
    /// has, a removed scope sheet, and a formula that does not parse or
    /// names a missing sheet.
    #[wasm_bindgen(js_name = setNamedFormula)]
    pub fn set_named_formula(&mut self, name: &str, scope: i32, source: &str) -> bool {
        let Ok(name_scope) = self.defined_name_scope(name, scope) else {
            return false;
        };
        let Some(ast) = parse_name(source)
            .ok()
            .and_then(|ast| self.resolve_sheets(ast).ok())
        else {
            return false;
        };

        let key = workbook_name_key(name);
        let definition = Definition::parsed(name.to_owned(), source.to_owned(), ast);
        self.bindings.names.insert(
            name_scope,
            key.clone(),
            name,
            DefinedName::Formula(Box::new(definition)),
        );
        self.rebind_name_users(vec![key]);
        self.recompute_all_sheets();
        true
    }

    /// The formula of the defined name `name` in `scope` (-1 for the
    /// workbook), or nothing when the name holds no formula there. A sheet
    /// rename, a sheet removal or a row or column edit can rewrite it.
    #[wasm_bindgen(js_name = namedFormulaSource)]
    pub fn named_formula_source(&self, name: &str, scope: i32) -> Option<String> {
        let name_scope = u32::try_from(scope).ok().map(SheetHandle::from_raw);
        match self
            .bindings
            .names
            .get(name_scope, &workbook_name_key(name))?
        {
            DefinedName::Formula(definition) => Some(definition.source.clone()),
            DefinedName::Range(_) => None,
        }
    }
}

impl CellStore {
    /// Bind the defined names of a formula on `formula_sheet`: each name
    /// becomes its table id, the name of a workbook table becomes a reference
    /// to that table, and a call of a name that holds a formula becomes a
    /// call of that formula's value. LET and LAMBDA names stay. Each use's
    /// shape is left clear for [`shapes::mark`].
    /// `reads_tables` is set when a name stands for a table.
    pub(super) fn bind_formula_names(
        &self,
        ast: Ast,
        formula_sheet: SheetHandle,
        reads_tables: &mut bool,
    ) -> Ast {
        let table = &self.bindings.names;
        bind_defined_names(ast, &mut |name, call| {
            if let Some(id) = (!call).then(|| self.sheet_qualified_name(name)).flatten() {
                return Some(Ast::DefinedName(id, false));
            }
            if let Some(whole) = (!call)
                .then(|| self.whole_table(name, formula_sheet))
                .flatten()
            {
                *reads_tables = true;
                return Some(whole);
            }
            let key = workbook_name_key(name);
            if call {
                let id = table.id(&key)?;
                return table
                    .holds_formula(id, formula_sheet)
                    .then_some(Ast::DefinedName(id, false));
            }
            table
                .intern(key, name)
                .map(|id| Ast::DefinedName(id, false))
        })
    }

    /// The data of the workbook table `name`, which its name alone reads, for
    /// a formula on `formula_sheet`. The definition of a name, on no sheet,
    /// keeps its table references unbound until a cell reads it.
    fn whole_table(&self, name: &str, formula_sheet: SheetHandle) -> Option<Ast> {
        self.bindings.tables.named(name)?;
        let written = WrittenTableRef::whole(Cow::Borrowed(name));
        if formula_sheet.is_none() {
            return Some(Ast::UnresolvedStructured(Box::new(written.into_owned())));
        }
        // The rows of a whole table don't depend on the formula's own row.
        let anywhere = AbsCellKey {
            sheet: formula_sheet,
            row: 0,
            column: 0,
        };
        self.bindings
            .tables
            .bind(&written, anywhere)
            .map(Ast::Structured)
    }

    /// The id of `text` when it is a name qualified by a live sheet of this
    /// workbook, as `Sheet2!Rate` or `'5 Day Roll'!RollLiquids` (the parser
    /// keeps the quotes); `None` for any other text, such as a name of a
    /// linked workbook.
    fn sheet_qualified_name(&self, text: &str) -> Option<NameId> {
        let (qualifier, name) = text.rsplit_once('!')?;
        let sheet_name = unquoted_sheet_name(qualifier);
        // A sheet of a linked workbook (`[Budget.xlsx]Annual`) is the link's.
        if is_external_sheet(&sheet_name) {
            return None;
        }
        let sheet = self.sheet_handle(&sheet_name)?;
        if !self.is_live(sheet) {
            return None;
        }
        self.bindings
            .names
            .intern_qualified(sheet, workbook_name_key(name), name, text)
    }

    /// The defined names of a formula on `sheet`, for its walks and its
    /// evaluation.
    pub(crate) const fn name_scope(&self, sheet: SheetHandle) -> NameScope<'_> {
        NameScope::new(&self.bindings, sheet)
    }

    /// Add to `changed` the names whose formula has a table reference: a
    /// table edit changes how the formulas that use them read.
    pub(super) fn add_names_over_tables(&self, changed: &mut Vec<String>) {
        for (_, spelling, definition) in self.bindings.names.definitions() {
            let DefinedName::Formula(formula) = definition else {
                continue;
            };
            let mut uses_table = false;
            for_each_table_ref(&formula.expression, &mut |_| uses_table = true);
            if uses_table {
                changed.push(workbook_name_key(spelling));
            }
        }
    }

    /// Add to `changed` every name whose formula uses a name in it, directly
    /// or through other names.
    fn add_names_using(&self, changed: &mut Vec<String>) {
        loop {
            let before = changed.len();
            self.bindings.names.add_direct_users(changed);
            if changed.len() == before {
                return;
            }
        }
    }

    /// After the names in `changed` (folded names) changed, give the
    /// formulas that use one, or a name whose formula uses one, their reads
    /// and flags again from their trees, which hold only the names' ids; the
    /// dependency index patches their reads and they recalculate. A formula
    /// whose tree a change does alter is parsed again from its text: one
    /// that calls a changed name or holds one unbound, one that reads a name
    /// a new table took, and one that reads a changed name and has a LET,
    /// whose tree is resolved in place.
    pub(super) fn rebind_name_users(&mut self, mut changed: Vec<String>) {
        if changed.is_empty() {
            return;
        }
        self.bind_name_definitions();
        self.add_names_using(&mut changed);
        let table = self.bindings.names.settled();
        let mut ids: Vec<NameId> = changed.iter().filter_map(|key| table.id(key)).collect();
        // A sheet-qualified use reads its name, so it changes with it.
        let qualified = table.qualified_uses_of(&ids);
        ids.extend(qualified);
        let names_table = |id: &NameId| {
            let entry = self.bindings.names.entry(*id);
            entry.is_some_and(|entry| self.bindings.tables.named(&entry.spelling).is_some())
        };
        let tables: Vec<NameId> = ids.iter().copied().filter(names_table).collect();
        let mut users = Vec::new();
        for (sheet, data) in SheetHandle::enumerate(self.sheets.iter()) {
            if !self.is_live(sheet) {
                continue;
            }
            let family = name_users_family(&data.formulas, &self.formula_slots);
            let asts = family.into_iter().filter_map(|formula| {
                let ast = self.formula_slots.get(formula)?.ast.as_ref()?;
                Some((formula, ast))
            });
            for (formula, ast) in asts {
                let callable = |id: NameId| self.bindings.names.holds_formula(id, sheet);
                let parse_again = match name_use(ast, (&ids, &tables), &changed, &callable) {
                    NameUse::None => continue,
                    NameUse::Read => false,
                    NameUse::Bound => true,
                };
                users.push((formula, parse_again));
            }
        }
        for (formula, parse_again) in users {
            let Some(at) = self.formula_slots.location(formula) else {
                continue;
            };
            if let Some(entry) = self.rebound_entry(formula, at, parse_again) {
                self.replace_bound_formula(at, entry);
            }
        }
    }

    /// The entry of the formula `formula` at `at` with its names bound
    /// again: parsed again from its text when `parse_again`, else its tree
    /// rebound in place.
    fn rebound_entry(
        &mut self,
        formula: FormulaId,
        at: AbsCellKey,
        parse_again: bool,
    ) -> Option<FormulaEntry> {
        if parse_again {
            let source = self
                .formula_slots
                .get(formula)
                .map(|entry| entry.source(&self.written_names()).into_owned())?;
            return Some(self.parse_formula_entry(&source, at.sheet, at.row, at.column));
        }
        let names = NameScope::new(&self.bindings, at.sheet);
        self.formula_slots.get_mut(formula).and_then(|entry| {
            crate::eval::place::with_formula_origin((at.row, at.column), || entry.rebound(names))
        })
    }

    /// Bind every name definition's formula again: its names to their ids
    /// and its calls to the names that hold a formula now. A formula whose
    /// reads would pass [`EXPANSION_NODE_LIMIT`] nodes, counting each name
    /// it uses at that name's size, becomes `#NUM!`. Then the shapes of the
    /// names in each formula are marked ([`Self::mark_definition_shapes`]).
    pub(super) fn bind_name_definitions(&mut self) {
        let table = self.bindings.names.settled();
        let mut written = Vec::new();
        for (entry_index, entry) in table.entries().iter().enumerate() {
            let formulas = entry.definitions.iter().enumerate().filter_map(
                |(definition_index, (scope, definition))| match definition {
                    DefinedName::Formula(formula) => Some((
                        (entry_index, definition_index),
                        scope.unwrap_or(SheetHandle::NONE),
                        formula.ast.clone(),
                    )),
                    DefinedName::Range(_) => None,
                },
            );
            written.extend(formulas);
        }
        let mut bound = Vec::with_capacity(written.len());
        for (at, sheet, ast) in written {
            // The bound tree is walked for its tables below.
            let mut expression = self.bind_formula_names(ast, sheet, &mut false);
            // A named LAMBDA reads its parameters from the call frame, like
            // one written in a formula.
            crate::eval::analysis::lambda::resolve_parameters(&mut expression);
            bound.push((at, expression));
        }
        let table = &mut self.bindings.names;
        for (at, expression) in &mut bound {
            if let Some(formula) = table.formula_at_position(*at) {
                set_bound_expression(formula, std::mem::replace(expression, Ast::Missing));
            }
        }
        for (at, _) in bound {
            let oversized = table.entries().get(at.0).is_some_and(|entry| {
                let scope = entry.definitions.get(at.1).and_then(|(scope, _)| *scope);
                NameId::at(at.0)
                    .is_some_and(|id| definition_size(table, (scope, id), 0) > EXPANSION_NODE_LIMIT)
            });
            if let Some(formula) = oversized.then(|| table.formula_at_position(at)).flatten() {
                formula.expression = Ast::Array(Box::new(ArrayLiteral {
                    columns: 1,
                    values: Rc::from([Value::Error(FormulaError::Num)]),
                }));
            }
        }
        self.mark_definition_shapes();
    }

    /// Follow a row (or, with `columns`, column) insertion or deletion on
    /// `edited_sheet` in every name's formula. Adds to `changed` the names
    /// that read differently: a name whose formula changed, and a name
    /// placed by the cell that reads it, since formulas moved.
    pub(super) fn shift_named_formulas(
        &mut self,
        edited_sheet: SheetHandle,
        (at, delta): (u32, i64),
        columns: bool,
        changed: &mut Vec<String>,
    ) {
        let sheets = &self.sheet_names;
        let shift = if columns { shift_cols } else { shift_rows };
        let shift_definition =
            |ast: &mut Ast| shift(ast, at, delta, SheetHandle::NONE, edited_sheet);
        for entry in self.bindings.names.entries_mut() {
            let mut moved = false;
            for formula in entry.formulas_mut() {
                let shifted = formula.rewrite(sheets, shift_definition);
                moved |= formula.positional || shifted;
            }
            if moved {
                changed.push(workbook_name_key(&entry.spelling));
            }
        }
    }

    /// Follow `count` rows (or, with `columns`, columns) of `edited_sheet`
    /// moved from `from` to `to` in every name: a named range's span and the
    /// references of a name's formula. Adds to `changed` the names that read
    /// differently.
    pub(super) fn move_named_references(
        &mut self,
        edited_sheet: SheetHandle,
        columns: bool,
        (from, count, to): (u32, u32, u32),
        changed: &mut Vec<String>,
    ) {
        let sheets = &self.sheet_names;
        for entry in self.bindings.names.entries_mut() {
            if entry.move_references(sheets, edited_sheet, columns, (from, count, to)) {
                changed.push(workbook_name_key(&entry.spelling));
            }
        }
    }

    /// Follow a block of cells that moves in every name: a name's formula
    /// as a cell's formula follows it, and a named range as a range in a
    /// formula does.
    pub(super) fn move_named_cells(&mut self, edit: &CellMove, changed: &mut Vec<String>) {
        let sheets = &self.sheet_names;
        for entry in self.bindings.names.entries_mut() {
            if entry.move_cells(sheets, edit) {
                changed.push(workbook_name_key(&entry.spelling));
            }
        }
    }

    /// Follow the rename of the sheet `handle` from `old_name` to `name` in
    /// every named formula: its references, and the names it qualifies by
    /// that sheet (`Sheet2!Rate`), which a definition keeps unbound.
    pub(super) fn rename_sheet_in_named_formulas(
        &mut self,
        handle: SheetHandle,
        old_name: &str,
        name: &str,
    ) {
        let sheets = &self.sheet_names;
        let formulas = self
            .bindings
            .names
            .entries_mut()
            .iter_mut()
            .flat_map(NameEntry::formulas_mut);
        for formula in formulas {
            formula.rewrite(sheets, |ast| {
                rename_sheet_refs(ast, handle, name) | rename_qualified_names(ast, old_name, name)
            });
        }
    }

    /// Turn a removed sheet's references into `#REF!`, adding the names
    /// whose formula changed to `changed`. The definitions scoped to that
    /// sheet are already removed.
    pub(super) fn remove_sheet_from_named_formulas(
        &mut self,
        handle: SheetHandle,
        changed: &mut Vec<String>,
    ) {
        let sheets = &self.sheet_names;
        for entry in self.bindings.names.entries_mut() {
            let mut invalidated = false;
            for formula in entry.formulas_mut() {
                invalidated |= formula.rewrite(sheets, |ast| invalidate_sheet_refs(ast, handle));
            }
            if invalidated {
                changed.push(workbook_name_key(&entry.spelling));
            }
        }
    }

    /// Follow the rename of a table or of its columns in every named formula:
    /// the table in `slot` was `previous`.
    pub(super) fn rename_table_in_named_formulas(&mut self, slot: u16, previous: &Table) {
        let Bindings { names, tables, .. } = &mut self.bindings;
        let Some(table) = tables.get(slot) else {
            return;
        };
        let renamed_columns: Vec<(&str, &str)> = previous
            .columns
            .iter()
            .filter_map(|old| {
                let column = table.columns.iter().find(|column| column.id == old.id)?;
                (column.name != old.name).then_some((old.name.as_str(), column.name.as_str()))
            })
            .collect();
        let is_renamed = previous.name != table.name;
        if !is_renamed && renamed_columns.is_empty() {
            return;
        }

        let new_column = |written: &str| {
            renamed_columns
                .iter()
                .find(|(old, _)| same_name(old, written))
                .map(|&(_, name)| name)
        };
        for formula in names
            .entries_mut()
            .iter_mut()
            .flat_map(NameEntry::formulas_mut)
        {
            formula.rewrite(&self.sheet_names, |ast| {
                let mut names_table = false;
                if is_renamed {
                    let written = std::mem::replace(ast, Ast::Missing);
                    *ast = bind_defined_names(written, &mut |name, call| {
                        if call || !same_name(name, &previous.name) {
                            return None;
                        }
                        names_table = true;
                        let whole = WrittenTableRef::whole(Cow::Borrowed(&table.name));
                        Some(Ast::UnresolvedStructured(Box::new(whole.into_owned())))
                    });
                }
                names_table | rename_table_refs(ast, (&previous.name, &table.name), &new_column)
            });
        }
    }

    pub(super) fn add_defined_name_memory(&self, metadata: &mut MemoryOwnerStats) {
        self.bindings.names.add_memory(metadata);
    }

    /// Every named formula's scope, name and formula, for a same-build
    /// transfer.
    pub(super) fn named_formula_sources(&self) -> impl Iterator<Item = FormulaSource<'_>> + '_ {
        self.bindings
            .names
            .definitions()
            .filter_map(|(scope, _, definition)| match definition {
                DefinedName::Formula(formula) => {
                    Some((scope, formula.name.as_str(), formula.source.as_str()))
                }
                DefinedName::Range(_) => None,
            })
    }

    /// Define a transferred name without binding formulas, which the
    /// transfer has not read yet.
    #[cfg(any(target_arch = "wasm32", test))]
    pub(super) fn insert_transferred_named_formula(
        &mut self,
        scope: Option<SheetHandle>,
        name: String,
        source: String,
    ) -> Result<(), String> {
        let ast = parse_name(&source)
            .ok()
            .and_then(|ast| self.resolve_sheets(ast).ok())
            .ok_or("invalid transferred defined name")?;
        let key = workbook_name_key(&name);
        let definition = Definition::parsed(name.clone(), source, ast);
        self.bindings.names.insert(
            scope,
            key,
            &name,
            DefinedName::Formula(Box::new(definition)),
        );
        Ok(())
    }
}

#[wasm_bindgen]
impl CellStore {
    /// Define `name` in `scope` (a sheet handle, or -1 for the workbook) as
    /// the cells `row_start..=row_end`, `col_start..=col_end` of `sheet`.
    /// It replaces a range or formula of the same name and scope, and the
    /// formulas that use the name are bound again. Rejects a name that is
    /// not formula-safe or that a table has, a removed sheet, and a range
    /// outside the sheet.
    #[wasm_bindgen(js_name = setNamedRange)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars and typed arrays"
    )]
    pub fn set_named_range(
        &mut self,
        name: &str,
        scope: i32,
        sheet: u32,
        row_start: usize,
        col_start: usize,
        row_end: usize,
        col_end: usize,
    ) -> bool {
        let handle = SheetHandle::from_raw(sheet);
        let Ok(name_scope) = self.defined_name_scope(name, scope) else {
            return false;
        };
        if !self.is_live(handle)
            || row_start > row_end
            || col_start > col_end
            || row_end >= self.sheets[handle].cells.row_count()
            || col_end >= self.sheets[handle].cells.n_cols()
        {
            return false;
        }
        let key = workbook_name_key(name);
        let definition = NamedRangeRef {
            name: name.to_owned(),
            scope: name_scope,
            sheet: handle,
            row_start: row_start as u32,
            col_start: col_start as u32,
            row_end: row_end as u32,
            col_end: col_end as u32,
        };
        let changed = vec![key.clone()];
        self.bindings
            .names
            .insert(name_scope, key, name, DefinedName::Range(definition));
        self.rebind_name_users(changed);
        self.recompute_all_sheets();
        true
    }

    /// Remove the defined name `name` in `scope` (-1 for the workbook),
    /// whether it refers to a range or holds a formula.
    #[wasm_bindgen(js_name = removeNamedRange)]
    pub fn remove_named_range(&mut self, name: &str, scope: i32) -> bool {
        let key = workbook_name_key(name);
        if !self
            .bindings
            .names
            .settled()
            .remove(u32::try_from(scope).ok().map(SheetHandle::from_raw), &key)
        {
            return false;
        }
        self.rebind_name_users(vec![key]);
        self.recompute_all_sheets();
        true
    }
}

/// A new defined name the workbook cannot take: it is not formula-safe, a
/// table has it, or its sheet is gone.
struct UnusableName;

impl CellStore {
    /// The scope of a new defined name `name`: `None` for the workbook (a
    /// negative `scope`), else the live sheet handle.
    fn defined_name_scope(
        &self,
        name: &str,
        scope: i32,
    ) -> Result<Option<SheetHandle>, UnusableName> {
        if name.is_empty()
            || !matches!(parse(name), Ok(Ast::Name(_)))
            || self.bindings.tables.named(name).is_some()
        {
            return Err(UnusableName);
        }
        match u32::try_from(scope).map(SheetHandle::from_raw) {
            Err(_) => Ok(None),
            Ok(sheet) if self.is_live(sheet) => Ok(Some(sheet)),
            Ok(_) => Err(UnusableName),
        }
    }

    /// Follow a row (or, with `columns`, column) insertion or deletion of
    /// `delta` at `at` on `edited_sheet` in every named range, adding the
    /// names it moved or removed to `changed`. A range the edit deletes
    /// whole is removed.
    pub(super) fn rebase_named_ranges(
        &mut self,
        edited_sheet: SheetHandle,
        (at, delta): (u32, i64),
        columns: bool,
        changed: &mut Vec<String>,
    ) {
        self.bindings
            .names
            .settled()
            .retain(&mut |_, spelling, definition| {
                let DefinedName::Range(range) = definition else {
                    return true;
                };
                if range.sheet != edited_sheet {
                    return true;
                }
                let (start, end) = if columns {
                    (&mut range.col_start, &mut range.col_end)
                } else {
                    (&mut range.row_start, &mut range.row_end)
                };
                let shifted = shift_range(*start, *end, at, delta);
                if shifted == Some((*start, *end)) {
                    return true;
                }
                changed.push(workbook_name_key(spelling));
                let Some(span) = shifted else {
                    return false;
                };
                (*start, *end) = span;
                true
            });
    }
}

/// The sheet name a qualifier writes, without its quotes: `'5 Day Roll'`
/// is `5 Day Roll`, and `'Bob''s'` is `Bob's`.
fn unquoted_sheet_name(qualifier: &str) -> Cow<'_, str> {
    qualifier
        .strip_prefix('\'')
        .and_then(|inner| inner.strip_suffix('\''))
        .map_or(Cow::Borrowed(qualifier), |inner| {
            Cow::Owned(inner.replace("''", "'"))
        })
}

/// Write the names in `ast` qualified by the sheet `old_name` with the
/// sheet's new `name`; whether any changed.
fn rename_qualified_names(ast: &mut Ast, old_name: &str, name: &str) -> bool {
    if let Ast::Name(text) = ast {
        let Some((qualifier, local)) = text.rsplit_once('!') else {
            return false;
        };
        if sheet_name_key(&unquoted_sheet_name(qualifier)) != sheet_name_key(old_name) {
            return false;
        }
        let mut renamed = String::new();
        write_sheet_name(name, sheet_name_needs_quotes(name), &mut renamed);
        renamed.push('!');
        renamed.push_str(local);
        *text = renamed.into_boxed_str();
        return true;
    }
    ast.fold_children_mut(&mut |child| rename_qualified_names(child, old_name, name))
}
